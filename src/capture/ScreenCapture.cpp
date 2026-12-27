// ─────────────────────────────────────────────────────────────────────────────
// ScreenCapture.cpp — 屏幕截图核心引擎实现
//
// 截图方案:
//   - 主方案: BitBlt GDI 截图（兼容性最好）
//   - 使用 OpenCV 编码/解码图像
//   - 剪贴板: CF_DIB + CF_BITMAP 双格式写入
// ─────────────────────────────────────────────────────────────────────────────

#include "capture/ScreenCapture.h"
#include "core/i18n/UiI18n.h"
#include "capture/ClipboardUtils.h"
#include "capture/WatermarkRenderer.h"
#include "capture/CaptureBackend.h"
#include "capture/CursorOverlay.h"
#include "core/events/EventBus.h"
#include "core/events/MainThreadDispatcher.h"
#include "capture/CaptureOverlay.h"
#include "capture/CaptureInteractionPolicy.h"
#include "core/logger/Logger.h"
#include "core/stats/FeatureUsage.h"
#include "core/stats/PerformanceMonitor.h"
#include "core/utils/TraceId.h"
#include "core/utils/OutOfProcessFileDialog.h"
#include "core/utils/WinUtils.h"
#include "core/utils/ThemeUtils.h"
#include "core/config/ConfigManager.h"
#include "ocr/OcrEngine.h"
#include "ocr/OcrResultWindow.h"
#include "capture/ScrollCapture.h"
#include "capture/ScrollCaptureOverlay.h"
#include "capture/ScrollCaptureEditorOverlay.h"
#include "capture/PinWindow.h"
#include "capture/CaptureHistory.h"
#include <commdlg.h>
#include <array>
#include <algorithm>
#include "capture/ShortcutHintOverlay.h"
#include "common/AtomicFile.h"

#include <opencv2/opencv.hpp>
#include <chrono>
#include <condition_variable>
#include <deque>
#include <iomanip>
#include <sstream>
#include <filesystem>
#include <fstream>
#include <functional>
#include <memory>
#include <mutex>
#include <thread>

namespace tools3000::capture {

namespace {
void releaseScrollCaptureWorkingSet() {
    tools3000::core::WinUtils::trimWorkingSet();
}

bool useChineseCaptureToast() {
    return tools3000::core::isUiLanguageChinese();
}
} // namespace

namespace {

// Incremented whenever ScreenCapture shuts down (or re-initializes). Delayed
// delivery continuations capture this epoch and become no-ops if the module
// was torn down while a clipboard write or UI dispatch was still in flight.
std::atomic<uint64_t> g_captureDeliveryEpoch{1};

bool isCaptureDeliveryEpochCurrent(uint64_t epoch) noexcept {
    return g_captureDeliveryEpoch.load(std::memory_order_acquire) == epoch;
}

// Moves the full-frame clipboard write (PNG/DIB/DIBV5/HDROP preparation and the
// system clipboard lock) off the UI thread. One FIFO worker keeps copy order
// deterministic; submit() only queues ref-counted image/PNG handles.
class AsyncClipboardCopyWorker final {
public:
    struct Job {
        cv::Mat image;
        std::wstring filePath;
        CaptureRegion region{};
        bool hasRegion = false;
        int padX = 0;
        int padY = 0;
        std::shared_ptr<const std::vector<uint8_t>> preEncodedPng;
        std::function<void(bool)> onDone;
    };

    static AsyncClipboardCopyWorker& instance() {
        static AsyncClipboardCopyWorker worker;
        return worker;
    }

    bool submit(Job job) {
        {
            std::lock_guard<std::mutex> lock(m_mutex);
            if (m_shuttingDown) return false;
            if (!m_worker.joinable()) {
                m_stopRequested = false;
                m_worker = std::thread([this]() { run(); });
            }
            m_jobs.push_back(std::move(job));
        }
        m_cv.notify_one();
        return true;
    }

    // Drain every queued clipboard write, then stop and join the worker.
    void shutdown() {
        std::thread workerToJoin;
        {
            std::lock_guard<std::mutex> lock(m_mutex);
            m_shuttingDown = true;
            m_stopRequested = true;
            workerToJoin = std::move(m_worker);
        }
        m_cv.notify_all();
        if (workerToJoin.joinable()) {
            if (workerToJoin.get_id() == std::this_thread::get_id()) {
                workerToJoin.detach();
            } else {
                workerToJoin.join();
            }
        }
        {
            std::lock_guard<std::mutex> lock(m_mutex);
            m_jobs.clear();
            m_busy = false;
            m_stopRequested = false;
            m_shuttingDown = false;
        }
        m_idleCv.notify_all();
    }

private:
    AsyncClipboardCopyWorker() = default;
    ~AsyncClipboardCopyWorker() { shutdown(); }

    void run() {
        for (;;) {
            Job job;
            bool allowCompletion = false;
            {
                std::unique_lock<std::mutex> lock(m_mutex);
                m_cv.wait(lock, [this]() { return !m_jobs.empty() || m_stopRequested; });
                if (m_jobs.empty()) break; // stop requested after all queued copies drained
                job = std::move(m_jobs.front());
                m_jobs.pop_front();
                m_busy = true;
                allowCompletion = !m_shuttingDown;
            }

            bool copied = false;
            try {
                const CaptureRegion* region = job.hasRegion ? &job.region : nullptr;
                const std::vector<uint8_t>* preEncoded =
                    (job.preEncodedPng && !job.preEncodedPng->empty())
                        ? job.preEncodedPng.get()
                        : nullptr;
                copied = ScreenCapture::instance().copyToClipboard(
                    job.image, job.filePath, region, job.padX, job.padY, preEncoded);
            } catch (...) {
                LOG_ERROR("ScreenCapture: background clipboard copy threw an exception");
                copied = false;
            }

            if (job.onDone && allowCompletion) {
                auto done = std::make_shared<std::function<void(bool)>>(std::move(job.onDone));
                auto task = [done, copied]() {
                    if (done && *done) (*done)(copied);
                };
                const bool posted =
                    tools3000::core::MainThreadDispatcher::instance().post(std::move(task));
                if (!posted && done && *done) {
                    // Dispatcher unavailable (tests/early boot). Shutdown epochs
                    // make stale continuations return before touching UI state.
                    (*done)(copied);
                }
            }

            {
                std::lock_guard<std::mutex> lock(m_mutex);
                m_busy = false;
            }
            m_idleCv.notify_all();
        }
    }

    std::mutex m_mutex;
    std::condition_variable m_cv;
    std::condition_variable m_idleCv;
    std::deque<Job> m_jobs;
    std::thread m_worker;
    bool m_stopRequested = false;
    bool m_shuttingDown = false;
    bool m_busy = false;
};

bool enqueueClipboardCopy(const cv::Mat& image,
                          std::wstring filePath,
                          const CaptureRegion* sourceRegion,
                          int padX,
                          int padY,
                          std::shared_ptr<const std::vector<uint8_t>> preEncodedPng,
                          std::function<void(bool)> onDone) {
    if (image.empty()) return false;
    AsyncClipboardCopyWorker::Job job;
    job.image = image;
    job.filePath = std::move(filePath);
    if (sourceRegion) {
        job.region = *sourceRegion;
        job.hasRegion = true;
    }
    job.padX = padX;
    job.padY = padY;
    job.preEncodedPng = std::move(preEncodedPng);
    job.onDone = std::move(onDone);
    const bool accepted = AsyncClipboardCopyWorker::instance().submit(std::move(job));
    if (!accepted) {
        LOG_WARN("ScreenCapture: clipboard copy dropped because capture worker is shutting down");
    }
    return accepted;
}

std::shared_ptr<const std::vector<uint8_t>> makeSharedPngBytes(std::vector<uint8_t>&& bytes) {
    if (bytes.empty()) return nullptr;
    return std::make_shared<const std::vector<uint8_t>>(std::move(bytes));
}

}  // namespace

ScreenCapture& ScreenCapture::instance() {
    static ScreenCapture inst;
    return inst;
}

bool ScreenCapture::initialize(HINSTANCE hInstance) {
    m_hInstance = hInstance;
    g_captureDeliveryEpoch.fetch_add(1, std::memory_order_acq_rel);

    // 初始化截图覆盖层
    auto& overlay = CaptureOverlay::instance();
    overlay.initialize(hInstance);
    overlay.setClosedCallback([this]() { m_capturing.store(false); });
    overlay.setCallback([this](const CaptureRegion& region, const cv::Mat& markedImage,
                               const CaptureCompletion& completion) {
        tools3000::core::TraceId::Scope scope;
        CaptureResult result;
        result.region = region;
        result.imageWidth = markedImage.cols;
        result.imageHeight = markedImage.rows;

        const CaptureOptions activeOpts = m_activeOptions;
        const auto decision = resolveCaptureDeliveryDecision(activeOpts, completion);
        const bool isZh = useChineseCaptureToast();

        // 底片纯净、出口压印：内存直达回调（如 OCR）使用无水印原图 markedImage，保存文件与复制剪贴板自动压印企业/品牌水印
        const bool needsExportWatermark = !markedImage.empty() &&
            (decision.shouldSaveExplicitly || decision.shouldSaveAutomatically ||
             decision.shouldCopyToClipboard || decision.shouldPromptSaveAsFallback);
        const cv::Mat deliverableImage = needsExportWatermark
            ? WatermarkRenderer::applyGlobalCaptureWatermarkIfEnabled(markedImage)
            : markedImage;
        const bool deliverableMatchesMarked =
            (!deliverableImage.empty() && deliverableImage.data == markedImage.data);

        const bool wantsSave = (decision.shouldSaveExplicitly || decision.shouldSaveAutomatically) && !deliverableImage.empty();
        const auto saveFormat = decision.shouldSaveExplicitly ? completion.format : activeOpts.format;
        const bool isQuickSave = (completion.action == CaptureCompletionAction::QuickSave);
        const std::string explicitSavePath = completion.filePath;
        const uint64_t deliveryEpoch = g_captureDeliveryEpoch.load(std::memory_order_acquire);

        // 单次极速 PNG 编码复用管线：
        // - 需同时写盘 (PNG) 与复制剪贴板时，只编码一次 sharedPngBytes 供文件保存、剪贴板 PNG/CF_HDROP 与历史记录共享；
        // - 自动保存场景关闭阻塞式 FlushFileBuffers（仍保留完整重解析点校验与原子替换），让首帧交付与剪贴板写入毫秒直达；
        // - 若自动保存为非 PNG 格式（JPG/WebP/BMP）且需复制剪贴板，优先写剪贴板并弹出 Toast，再写非 PNG 文件，不拖慢粘贴手感。
        std::vector<uint8_t> sharedPngBytes;
        const bool needsSharedPng =
            !deliverableImage.empty() &&
            (decision.shouldCopyToClipboard || (wantsSave && saveFormat == ImageFormat::PNG));
        if (needsSharedPng) {
            sharedPngBytes = encodeImage(deliverableImage, ImageFormat::PNG, activeOpts.quality);
        }
        auto pngBytes = makeSharedPngBytes(std::move(sharedPngBytes));

        const bool saveBeforeClipboard =
            wantsSave && (decision.shouldSaveExplicitly || saveFormat == ImageFormat::PNG || !decision.shouldCopyToClipboard);
        auto persistImage = [this, activeOpts, decision, saveFormat, isZh, deliverableImage, pngBytes, explicitSavePath](
                                CaptureResult& outResult) {
            std::vector<uint8_t> nonPngEncoded;
            const std::vector<uint8_t>* encodedPtr = pngBytes ? pngBytes.get() : nullptr;
            if (saveFormat != ImageFormat::PNG) {
                nonPngEncoded = encodeImage(deliverableImage, saveFormat, activeOpts.quality);
                encodedPtr = &nonPngEncoded;
            }
            if (encodedPtr && !encodedPtr->empty()) {
                const std::string path = decision.shouldSaveExplicitly
                    ? explicitSavePath
                    : activeOpts.savePath.empty()
                        ? generateSavePath(saveFormat)
                        : activeOpts.savePath;
                const bool flushToDisk = decision.shouldSaveExplicitly;
                outResult.filePath = saveToFile(*encodedPtr, path, saveFormat, flushToDisk);
                if (decision.shouldSaveExplicitly) {
                    tools3000::core::EventBus::instance().publish(tools3000::core::ShowToastEvent{
                        outResult.filePath.empty()
                            ? (tools3000::core::trWCstrFor(isZh, L"截图保存失败", L"Failed to save screenshot"))
                            : (tools3000::core::trWCstrFor(isZh, L"截图已保存", L"Screenshot saved"))});
                }
            }
        };

        if (saveBeforeClipboard) {
            persistImage(result);
        }

        // 复制到剪贴板：仅在显式复制 (Copy) 或用户开启了 copyToClipboard 时写入，绝不在关闭开关或快捷键 OCR 时污染剪贴板。
        // 实际整帧剪贴板写入在后台线程完成后回到 UI 线程继续“保存后段 → Toast → 历史 → OCR 回调”的原顺序。
        const bool copyAttempted = decision.shouldCopyToClipboard && !deliverableImage.empty();
        auto finishDelivery = [this, activeOpts, decision, result, isZh, region, markedImage,
                               deliverableMatchesMarked, isQuickSave, wantsSave, saveBeforeClipboard,
                               copyAttempted, pngBytes, persistImage, deliveryEpoch](bool copiedOk) mutable {
            if (!isCaptureDeliveryEpochCurrent(deliveryEpoch)) return;

            if (copyAttempted && !isQuickSave) {
                tools3000::core::EventBus::instance().publish(tools3000::core::ShowToastEvent{
                    copiedOk
                        ? tools3000::core::trWCstrFor(isZh, L"截图已复制到剪贴板", L"Screenshot copied to clipboard")
                        : tools3000::core::trWCstrFor(isZh, L"截图复制到剪贴板失败", L"Failed to copy screenshot to clipboard")});
            }

            if (wantsSave && !saveBeforeClipboard) {
                persistImage(result);
            }
            if (isQuickSave) {
                if (result.filePath.empty()) {
                    tools3000::core::EventBus::instance().publish(tools3000::core::ShowToastEvent{
                        tools3000::core::trWCstrFor(isZh, L"截图保存失败", L"Failed to save screenshot")});
                } else if (copiedOk) {
                    tools3000::core::EventBus::instance().publish(tools3000::core::ShowToastEvent{
                        tools3000::core::trWCstrFor(isZh, L"截图已保存并复制到剪贴板", L"Screenshot saved and copied to clipboard")});
                } else {
                    tools3000::core::EventBus::instance().publish(tools3000::core::ShowToastEvent{
                        tools3000::core::trWCstrFor(isZh, L"截图已保存", L"Screenshot saved")});
                }
            } else if (!decision.shouldCopyToClipboard &&
                       !decision.shouldSaveExplicitly &&
                       decision.shouldSaveAutomatically &&
                       !decision.shouldInvokeMemoryCallback) {
                tools3000::core::EventBus::instance().publish(tools3000::core::ShowToastEvent{
                    result.filePath.empty()
                        ? (tools3000::core::trWCstrFor(isZh, L"截图保存失败", L"Failed to save screenshot"))
                        : (tools3000::core::trWCstrFor(isZh, L"截图已保存", L"Screenshot saved"))});
            } else if (!decision.shouldCopyToClipboard &&
                       !decision.shouldSaveExplicitly &&
                       !decision.shouldSaveAutomatically &&
                       !decision.shouldInvokeMemoryCallback) {
                tools3000::core::EventBus::instance().publish(tools3000::core::ShowToastEvent{
                    decision.shouldRecordHistory
                        ? (tools3000::core::trWCstrFor(isZh, L"截图已完成（已存入历史）", L"Screenshot completed (saved to history)"))
                        : (tools3000::core::trWCstrFor(isZh, L"截图已完成", L"Screenshot completed"))});
            }

            if (decision.shouldRecordHistory) {
                const std::vector<uint8_t>* historyPreEncoded =
                    (deliverableMatchesMarked && pngBytes && !pngBytes->empty()) ? pngBytes.get() : nullptr;
                CaptureHistory::instance().push(markedImage, region, result.filePath, historyPreEncoded);
            }

            result.success = true;
            LOG_INFO("截图完成: {}x{}", result.imageWidth, result.imageHeight);

            if (decision.shouldInvokeMemoryCallback && !markedImage.empty()) {
                activeOpts.onImageCaptured(markedImage, region);
            }

            if (m_callback) m_callback(result);
        };

        if (copyAttempted) {
            const std::wstring widePath = tools3000::core::WinUtils::utf8ToWstring(result.filePath);
            const int padX = (deliverableImage.cols > region.width && region.width > 0)
                ? (deliverableImage.cols - region.width) / 2 : 0;
            const int padY = (deliverableImage.rows > region.height && region.height > 0)
                ? (deliverableImage.rows - region.height) / 2 : 0;
            // On rejection (shutdown in progress) the continuation is dropped
            // together with its queued job; no UI work runs after teardown.
            (void)enqueueClipboardCopy(deliverableImage, widePath, &region, padX, padY, pngBytes,
                                       std::move(finishDelivery));
            return;
        }

        finishDelivery(false);
    });

    overlay.setOcrCallback([this](const CaptureRegion& region, const cv::Mat& cropped) {
        if (cropped.empty()) return;
        const bool isZh = useChineseCaptureToast();
        const uint64_t myGen = m_ocrGeneration.fetch_add(1, std::memory_order_acq_rel) + 1;
        m_ocrRunning.store(true, std::memory_order_release);

        wchar_t testModeBuf[8]{};
        const bool inTestMode = GetEnvironmentVariableW(
            L"TOOLS3000_TEST_MODE", testModeBuf, static_cast<DWORD>(std::size(testModeBuf))) > 0 &&
            testModeBuf[0] == L'1';
        const bool pinLiveTextOnCapture = tools3000::core::ConfigManager::instance().get<bool>(
            "/ocr/pinLiveTextOnCapture", !inTestMode);
        const bool showResultWindow = tools3000::core::ConfigManager::instance().get<bool>(
            "/ocr/showResultWindow", true);

        cv::Mat img = cropped.clone();
        CaptureRegion capturedReg = region;
        RECT anchorRc{
            capturedReg.x,
            capturedReg.y,
            capturedReg.x + (std::max)(1, capturedReg.width),
            capturedReg.y + (std::max)(1, capturedReg.height)
        };

        std::weak_ptr<PinWindow> weakLivePin;
        if (pinLiveTextOnCapture) {
            auto livePin = PinWindow::create(
                img, capturedReg.x, capturedReg.y, 0.0f, {}, {}, {}, /*autoStartLiveOcr=*/false);
            if (livePin) {
                livePin->setOcrInFlightForTest(true);
                if (livePin->hwnd() && IsWindow(livePin->hwnd())) {
                    GetWindowRect(livePin->hwnd(), &anchorRc);
                    InvalidateRect(livePin->hwnd(), nullptr, FALSE);
                }
                weakLivePin = livePin;
            }
        }

        if (showResultWindow) {
            tools3000::ocr::OcrResultWindow::instance().showResult(
                tools3000::core::trUtf8CstrFor(isZh, "正在识别...", "Recognizing..."),
                &anchorRc);
        } else if (!pinLiveTextOnCapture) {
            tools3000::core::EventBus::instance().publish(tools3000::core::ShowToastEvent{
                tools3000::core::trWCstrFor(isZh, L"正在识别...", L"Recognizing...")});
        }

        std::string traceId = tools3000::core::TraceId::current();
        std::jthread prevWorker = std::move(m_ocrWorker);
        m_ocrWorker = std::jthread([this, prev = std::move(prevWorker), img = std::move(img),
                                    weakLivePin, anchorRc, pinLiveTextOnCapture, myGen, traceId]() mutable {
            if (prev.joinable()) {
                prev.join();
            }
            if (m_ocrGeneration.load(std::memory_order_acquire) != myGen) {
                if (weakLivePin.lock()) {
                    tools3000::core::MainThreadDispatcher::instance().post([weakLivePin]() {
                        if (auto stalePin = weakLivePin.lock()) {
                            stalePin->setOcrInFlightForTest(false);
                        }
                    });
                }
                return;
            }

            tools3000::core::TraceId::setCurrent(traceId);
            const bool zh = useChineseCaptureToast();
            std::string displayText;
            tools3000::ocr::OcrPageExtraction page;
            try {
                page = tools3000::ocr::OcrEngine::instance().extractPage(img);
                std::string fullText;
                for (const auto& r : page.lines) fullText += r.text + "\r\n";
                if (fullText.empty() && !page.qrCodes.empty()) {
                    for (const auto& q : page.qrCodes) fullText += q.text + "\r\n";
                }
                if (!fullText.empty()) {
                    if (m_ocrGeneration.load(std::memory_order_acquire) == myGen &&
                        tools3000::core::ConfigManager::instance().get<bool>("/ocr/copyResult", true)) {
                        tools3000::core::WinUtils::copyToClipboard(fullText);
                    }
                    LOG_INFO("OCR 提取完成, 行数={}", page.lines.size());
                    displayText = std::move(fullText);
                } else {
                    LOG_WARN("OCR 未提取到文字");
                    displayText = tools3000::core::trUtf8CstrFor(zh, "未识别到文字", "No text recognized");
                }
            } catch (const std::exception& e) {
                LOG_ERROR("OCR(覆盖层) 异常: {}", e.what());
                displayText = tools3000::core::trUtf8CstrFor(zh, "识别失败", "Recognition failed");
            } catch (...) {
                LOG_ERROR("OCR(覆盖层) 未知异常");
                displayText = tools3000::core::trUtf8CstrFor(zh, "识别失败", "Recognition failed");
            }

            if (m_ocrGeneration.load(std::memory_order_acquire) != myGen) {
                if (weakLivePin.lock()) {
                    tools3000::core::MainThreadDispatcher::instance().post([weakLivePin]() {
                        if (auto stalePin = weakLivePin.lock()) {
                            stalePin->setOcrInFlightForTest(false);
                        }
                    });
                }
                return;
            }
            m_ocrRunning.store(false, std::memory_order_release);

            const bool shouldShowPanel = tools3000::core::ConfigManager::instance().get<bool>("/ocr/showResultWindow", true);
            const bool hasLiveContent = !page.lines.empty() || !page.qrCodes.empty();
            std::wstring ocrBadge;
            std::wstring ocrDetail;
            tools3000::ocr::OcrEngine::formatEngineProvenance(
                page.engineSources, page.elapsedMs, zh, ocrBadge, ocrDetail);
            if (pinLiveTextOnCapture) {
                tools3000::core::MainThreadDispatcher::instance().post(
                    [weakLivePin, hasLiveContent, anchorRc,
                     lines = std::move(page.lines), qrs = std::move(page.qrCodes),
                     sources = std::move(page.engineSources), elapsedMs = page.elapsedMs,
                     ocrBadge = std::move(ocrBadge), ocrDetail = std::move(ocrDetail),
                     shouldShowPanel, text = displayText]() mutable {
                        RECT currentAnchor = anchorRc;
                        if (auto pin = weakLivePin.lock()) {
                            if (hasLiveContent) {
                                pin->injectRecognizedPage(std::move(lines), std::move(qrs), std::move(sources), elapsedMs);
                                if (pin->hwnd() && IsWindow(pin->hwnd())) {
                                    GetWindowRect(pin->hwnd(), &currentAnchor);
                                }
                            } else {
                                pin->setOcrInFlightForTest(false);
                                pin->close();
                            }
                        }
                        if (shouldShowPanel) {
                            tools3000::ocr::OcrResultWindow::instance().showResult(
                                text, hasLiveContent ? &currentAnchor : nullptr, ocrBadge, ocrDetail);
                        }
                    });
            } else if (shouldShowPanel) {
                tools3000::core::MainThreadDispatcher::instance().post(
                    [text = std::move(displayText), anchorRc,
                     ocrBadge = std::move(ocrBadge), ocrDetail = std::move(ocrDetail)]() {
                        tools3000::ocr::OcrResultWindow::instance().showResult(text, &anchorRc, ocrBadge, ocrDetail);
                    });
            } else {
                const bool copied = tools3000::core::ConfigManager::instance().get<bool>("/ocr/copyResult", true);
                tools3000::core::EventBus::instance().publish(tools3000::core::ShowToastEvent{
                    copied
                        ? (tools3000::core::trWCstrFor(zh, L"OCR 识别完成并已复制", L"OCR completed and copied"))
                        : (tools3000::core::trWCstrFor(zh, L"OCR 识别完成", L"OCR completed"))});
                tools3000::core::WinUtils::trimWorkingSet();
            }
        });
    });

    overlay.setTranslateCallback([](const CaptureRegion& region, const cv::Mat& cropped) {
        if (cropped.empty()) return;
        cv::Mat img = cropped.clone();
        CaptureRegion capturedReg = region;
        CaptureHistory::instance().push(img, capturedReg);
        const POINT spawnPos = PinWindow::calculateSmartSpawnPosition(
            img.cols, img.rows, nullptr, &capturedReg, 0, 0);
        auto livePin = PinWindow::create(
            img, spawnPos.x, spawnPos.y, 0.0f, {}, {}, {}, /*autoStartLiveOcr=*/false);
        if (livePin) {
            livePin->translateInPlace(/*selectedOnly=*/false);
        }
    });

    ScrollCapture::instance().setProgressCallback([](const cv::Mat& preview, int frameCount) {
        ScrollCaptureOverlay::instance().updatePreview(preview, frameCount);
    });
    ScrollCapture::instance().setCompletionCallback([this](const ScrollCaptureResult& result) {
        tools3000::core::TraceId::Scope scope;
        tools3000::core::MainThreadDispatcher::instance().post([] {
            ShortcutHintOverlay::instance().hide();
            ScrollCaptureOverlay::instance().hide();
        });
        if (result.cancelled || result.action == ScrollFinishAction::Cancelled) {
            releaseScrollCaptureWorkingSet();
            return;
        }
        if (!result.success || result.stitchedImage.empty()) {
            LOG_ERROR("长截图失败: {}", result.errorMessage);
            tools3000::core::EventBus::instance().publish(tools3000::core::ShowToastEvent{
                useChineseCaptureToast()
                    ? L"长截图失败，请重试"
                    : L"Scrolling capture failed, please retry"});
            releaseScrollCaptureWorkingSet();
            return;
        }

        // 点击「完成」或按 Enter 时无缝拉起 Smartisan 式首尾无损裁切与精修工作台；
        // 若用户显式按 Ctrl+C / Ctrl+T / Ctrl+S 则保持极客零延迟直出
        if (result.action == ScrollFinishAction::Confirm) {
            cv::Mat stitchedCopy = result.stitchedImage.clone();
            const int frames = result.frameCount;
            tools3000::core::MainThreadDispatcher::instance().post([this, stitchedCopy, frames]() {
                const bool opened = ScrollCaptureEditorOverlay::instance().show(
                    stitchedCopy, frames,
                    [this](const cv::Mat& editedImg, ScrollFinishAction finalAction, int outFrames) {
                        if (finalAction == ScrollFinishAction::Cancelled || editedImg.empty()) {
                            releaseScrollCaptureWorkingSet();
                            return;
                        }
                        finishScrollCaptureDelivery(editedImg, static_cast<int>(finalAction), outFrames);
                    });
                if (!opened) {
                    finishScrollCaptureDelivery(stitchedCopy, static_cast<int>(ScrollFinishAction::Confirm), frames);
                }
            });
            return;
        }

        finishScrollCaptureDelivery(result.stitchedImage, static_cast<int>(result.action), result.frameCount);
    });

    LOG_INFO("截图引擎已初始化");
    return true;
}

void ScreenCapture::finishScrollCaptureDelivery(const cv::Mat& finalImage, int finishActionCode, int frameCount) {
    if (finalImage.empty()) {
        releaseScrollCaptureWorkingSet();
        return;
    }
    const CaptureOptions activeOpts = m_activeOptions;
    const bool isZh = useChineseCaptureToast();
    const auto action = static_cast<ScrollFinishAction>(finishActionCode);
    const bool forceCopy = (action == ScrollFinishAction::Copy);
    const bool forceSave = (action == ScrollFinishAction::QuickSave);
    const bool shouldCopy = forceCopy || activeOpts.copyToClipboard;
    const bool shouldSave = activeOpts.saveToFile || forceSave;
    const uint64_t deliveryEpoch = g_captureDeliveryEpoch.load(std::memory_order_acquire);
    std::vector<uint8_t> sharedPngBytes;
    if (shouldCopy || (shouldSave && activeOpts.format == ImageFormat::PNG)) {
        sharedPngBytes = encodeImage(finalImage, ImageFormat::PNG, activeOpts.quality);
    }
    auto pngBytes = makeSharedPngBytes(std::move(sharedPngBytes));

    std::string savedPath;
    if (shouldSave && activeOpts.format == ImageFormat::PNG && pngBytes && !pngBytes->empty()) {
        std::string path = activeOpts.savePath.empty()
            ? generateSavePath(activeOpts.format)
            : activeOpts.savePath;
        savedPath = saveToFile(*pngBytes, path, activeOpts.format, forceSave);
    }
    const std::wstring wideSavedPath = tools3000::core::WinUtils::utf8ToWstring(savedPath);

    // The clipboard write completes on the background worker; non-PNG save,
    // history, toasts and Pin/SaveAs dispatch continue on the UI thread in the
    // same order as the previous synchronous path.
    auto finishDelivery = [this, activeOpts, isZh, action, forceSave, shouldSave, finalImage, pngBytes,
                           savedPath = std::move(savedPath), frameCount, deliveryEpoch](bool copied) mutable {
        if (!isCaptureDeliveryEpochCurrent(deliveryEpoch)) return;

        if (shouldSave && activeOpts.format != ImageFormat::PNG) {
            auto encoded = encodeImage(finalImage, activeOpts.format, activeOpts.quality);
            if (!encoded.empty()) {
                std::string path = activeOpts.savePath.empty()
                    ? generateSavePath(activeOpts.format)
                    : activeOpts.savePath;
                savedPath = saveToFile(encoded, path, activeOpts.format, forceSave);
            }
        }
        CaptureRegion historyRegion{};
        historyRegion.width = finalImage.cols;
        historyRegion.height = finalImage.rows;
        if (activeOpts.recordHistory) {
            CaptureHistory::instance().push(
                finalImage,
                historyRegion,
                savedPath,
                (pngBytes && !pngBytes->empty()) ? pngBytes.get() : nullptr);
        }

        if (action == ScrollFinishAction::Pin) {
            cv::Mat pinnedImg = finalImage;
            tools3000::core::MainThreadDispatcher::instance().post([pinnedImg]() {
                POINT cur{};
                GetCursorPos(&cur);
                const HMONITOR mon = MonitorFromPoint(cur, MONITOR_DEFAULTTONEAREST);
                MONITORINFO mi{sizeof(mi)};
                float initialScale = 1.0f;
                int workW = 1920;
                int workH = 1080;
                RECT workRect{0, 0, 1920, 1080};
                if (GetMonitorInfoW(mon, &mi)) {
                    workRect = mi.rcWork;
                    workW = std::max(1L, workRect.right - workRect.left);
                    workH = std::max(1L, workRect.bottom - workRect.top);
                }
                const float maxFitH = static_cast<float>(workH) * 0.84f;
                const float maxFitW = static_cast<float>(workW) * 0.80f;
                if (pinnedImg.rows > maxFitH || pinnedImg.cols > maxFitW) {
                    initialScale = std::clamp(
                        std::min(maxFitW / pinnedImg.cols, maxFitH / pinnedImg.rows),
                        0.18f, 1.0f);
                }
                const int dispW = static_cast<int>(std::lround(pinnedImg.cols * initialScale));
                const int dispH = static_cast<int>(std::lround(pinnedImg.rows * initialScale));
                const int spawnX = workRect.left + (workW - dispW) / 2;
                const int spawnY = workRect.top + (workH - dispH) / 2;
                if (auto pin = PinWindow::create(pinnedImg, spawnX, spawnY)) {
                    if (initialScale < 0.995f) {
                        pin->setScale(initialScale);
                    }
                }
                releaseScrollCaptureWorkingSet();
            });
            tools3000::core::EventBus::instance().publish(tools3000::core::ShowToastEvent{
                copied
                    ? (tools3000::core::trWCstrFor(isZh, L"长截图已贴图并复制", L"Long screenshot pinned and copied"))
                    : (tools3000::core::trWCstrFor(isZh, L"长截图已贴图", L"Long screenshot pinned"))});
            LOG_INFO("长截图已保存，共 {} 帧", frameCount);
            return;
        }

        // 仅在显式另存为时弹出文件目录对话框；关闭自动保存后确认长截图不再擅自弹窗
        const bool promptSaveAs = (action == ScrollFinishAction::SaveAs);
        if (promptSaveAs) {
            cv::Mat imgToSave = finalImage;
            const ImageFormat defFmt = activeOpts.format;
            const int quality = activeOpts.quality;
            tools3000::core::MainThreadDispatcher::instance().post([this, imgToSave, defFmt, quality]() {
                const wchar_t* defExt = (defFmt == ImageFormat::JPEG) ? L"jpg"
                                      : (defFmt == ImageFormat::BMP)  ? L"bmp"
                                      : (defFmt == ImageFormat::WebP) ? L"webp" : L"png";
                tools3000::core::FileDialogRequest req;
                req.mode = tools3000::core::FileDialogMode::SaveFile;
                req.defaultExtension = defExt;
                req.defaultFileName = std::wstring(L"乾坤_LongCapture.") + defExt;
                req.initialFilterIndex = (defFmt == ImageFormat::JPEG) ? 2u
                                       : (defFmt == ImageFormat::BMP)  ? 3u
                                       : (defFmt == ImageFormat::WebP) ? 4u : 1u;
                req.filters = {
                    {L"PNG Image (*.png)", L"*.png"},
                    {L"JPEG Image (*.jpg;*.jpeg)", L"*.jpg;*.jpeg"},
                    {L"Bitmap (*.bmp)", L"*.bmp"},
                    {L"WebP Image (*.webp)", L"*.webp"},
                };
                const auto dlgRes = tools3000::core::OutOfProcessFileDialog::show(req);
                if (dlgRes.accepted && !dlgRes.selectedPath.empty()) {
                    std::filesystem::path selected = dlgRes.selectedPath;
                    ImageFormat chosenFmt = ImageFormat::PNG;
                    if (dlgRes.selectedFilterIndex == 2) chosenFmt = ImageFormat::JPEG;
                    else if (dlgRes.selectedFilterIndex == 3) chosenFmt = ImageFormat::BMP;
                    else if (dlgRes.selectedFilterIndex == 4) chosenFmt = ImageFormat::WebP;
                    if (!selected.has_extension()) {
                        selected += (chosenFmt == ImageFormat::JPEG) ? L".jpg"
                                  : (chosenFmt == ImageFormat::BMP)  ? L".bmp"
                                  : (chosenFmt == ImageFormat::WebP) ? L".webp" : L".png";
                    }
                    auto encoded = encodeImage(imgToSave, chosenFmt, quality);
                    if (!encoded.empty()) {
                        saveToFile(encoded, tools3000::core::WinUtils::wstringToUtf8(selected.wstring()), chosenFmt);
                        tools3000::core::EventBus::instance().publish(tools3000::core::ShowToastEvent{
                            useChineseCaptureToast() ? L"长截图已保存" : L"Long screenshot saved"});
                    }
                }
                releaseScrollCaptureWorkingSet();
            });
            LOG_INFO("长截图已保存，共 {} 帧", frameCount);
            return;
        }

        if (forceSave) {
            tools3000::core::EventBus::instance().publish(tools3000::core::ShowToastEvent{
                savedPath.empty()
                    ? (tools3000::core::trWCstrFor(isZh, L"截图保存失败", L"Failed to save screenshot"))
                    : (tools3000::core::trWCstrFor(isZh, L"长截图已保存", L"Long screenshot saved"))});
        } else {
            tools3000::core::EventBus::instance().publish(tools3000::core::ShowToastEvent{
                savedPath.empty()
                    ? (copied
                        ? (tools3000::core::trWCstrFor(isZh, L"长截图已复制到剪贴板", L"Long screenshot copied to clipboard"))
                        : (tools3000::core::trWCstrFor(isZh, L"长截图已完成", L"Long screenshot completed")))
                    : (tools3000::core::trWCstrFor(isZh, L"长截图已保存", L"Long screenshot saved"))});
        }
        LOG_INFO("长截图已保存，共 {} 帧", frameCount);
        releaseScrollCaptureWorkingSet();
    };

    if (shouldCopy) {
        (void)enqueueClipboardCopy(finalImage, wideSavedPath, nullptr, 0, 0, pngBytes, std::move(finishDelivery));
        return;
    }
    finishDelivery(false);
}
void ScreenCapture::shutdown() {
    // Invalidate delayed delivery continuations first, then drain and join the
    // clipboard worker so no background clipboard write outlives the plugin.
    g_captureDeliveryEpoch.fetch_add(1, std::memory_order_acq_rel);
    AsyncClipboardCopyWorker::instance().shutdown();
    ScrollCapture::instance().shutdown();
    ScrollCaptureOverlay::instance().hide();
    ScrollCaptureEditorOverlay::instance().hide();
    if (m_ocrWorker.joinable()) m_ocrWorker.join();
    m_ocrRunning.store(false);
    CaptureOverlay::instance().shutdown();
    m_capturing.store(false);
    LOG_INFO("截图引擎已关闭");
}

// ─────────────────────────────────────────────────────────────────────────────
// 截图入口
// ─────────────────────────────────────────────────────────────────────────────

void ScreenCapture::startCapture(const CaptureOptions& options) {
    if (options.autoBypassFullscreen) {
        HWND fg = GetForegroundWindow();
        if (fg && tools3000::core::WinUtils::shouldBypassCaptureForWindow(fg)) {
            LOG_INFO("前台处于全屏独占应用，自动免打扰跳过截图: hwnd=0x{:X}", reinterpret_cast<uintptr_t>(fg));
            return;
        }
    }

    // 防御性状态自愈：如果底层覆盖层已闲置，强制重置 m_capturing 标志
    if (CaptureOverlay::instance().state() == OverlayState::Idle) {
        m_capturing.store(false);
    }

    bool expected = false;
    if (!m_capturing.compare_exchange_strong(expected, true)) {
        LOG_WARN("截图已在进行中");
        return;
    }
    if (options.recordHistory || options.copyToClipboard || options.saveToFile) {
        tools3000::core::FeatureUsage::note("screenshot.run");
    }

    tools3000::core::TraceId::Scope scope;
    m_activeOptions = options;

    // 启动区域选择覆盖层
    CaptureOverlay::instance().startSelection(options);

}

CaptureResult ScreenCapture::captureFullScreen(const CaptureOptions& options) {
    tools3000::core::TraceId::Scope scope;
    LOG_INFO("执行全屏截图");

    // 获取虚拟屏幕区域（多显示器）
    CaptureRegion fullRegion;
    fullRegion.x = GetSystemMetrics(SM_XVIRTUALSCREEN);
    fullRegion.y = GetSystemMetrics(SM_YVIRTUALSCREEN);
    fullRegion.width = GetSystemMetrics(SM_CXVIRTUALSCREEN);
    fullRegion.height = GetSystemMetrics(SM_CYVIRTUALSCREEN);

    return captureRegion(fullRegion, options);
}

CaptureResult ScreenCapture::captureWindow(HWND hwnd, const CaptureOptions& options) {
    tools3000::core::TraceId::Scope scope;

    if (!hwnd || !IsWindow(hwnd)) {
        return { false, "", {}, 0, 0, useChineseCaptureToast() ? "无效的窗口句柄" : "Invalid window handle" };
    }

    RECT rc;
    GetWindowRect(hwnd, &rc);

    CaptureRegion region;
    region.x = rc.left;
    region.y = rc.top;
    region.width = rc.right - rc.left;
    region.height = rc.bottom - rc.top;

    LOG_INFO("截取窗口: hwnd={}, region=({},{})x{}x{}", 
             reinterpret_cast<uintptr_t>(hwnd), region.x, region.y, region.width, region.height);

    return captureRegion(region, options);
}

CaptureResult ScreenCapture::captureRegion(const CaptureRegion& region, const CaptureOptions& options) {
    tools3000::core::TraceId::Scope scope;
    CaptureResult result;

    if (!region.isValid() || region.width > 32768 || region.height > 32768) {
        result.errorMessage = useChineseCaptureToast() ? "无效的截图区域" : "Invalid capture region";
        LOG_ERROR("截图失败: {}", result.errorMessage);
        return result;
    }

    m_activeOptions = options;

    // 截取屏幕
    tools3000::core::PerfTimer captureTimer("screenshot");
    auto image = captureScreen(region);
    captureTimer.stop();
    if (!image || image->empty()) {
        result.errorMessage = useChineseCaptureToast() ? "屏幕截图失败" : "Screen capture failed";
        LOG_ERROR("截图失败: {}", result.errorMessage);
        return result;
    }

    result.region = region;
    result.imageWidth = image->cols;
    result.imageHeight = image->rows;

    std::vector<uint8_t> sharedPngBytes;
    if (options.copyToClipboard || (options.saveToFile && options.format == ImageFormat::PNG)) {
        sharedPngBytes = encodeImage(*image, ImageFormat::PNG, options.quality);
    }

    // 保存到文件（PNG 格式先写盘到 OS 页缓存再供剪贴板 CF_HDROP 复用，0 重复编码）
    if (options.saveToFile && options.format == ImageFormat::PNG && !sharedPngBytes.empty()) {
        std::string path = options.savePath.empty()
            ? generateSavePath(options.format)
            : options.savePath;
        result.filePath = saveToFile(sharedPngBytes, path, options.format, /*flushToDisk=*/false);
        if (!result.filePath.empty()) {
            LOG_INFO("截图已保存: path={}, size={}KB", result.filePath, sharedPngBytes.size() / 1024);
        }
    }

    // 复制到剪贴板（后台线程写入；copyToClipboard=false 时绝不入队、不污染剪贴板）
    if (options.copyToClipboard) {
        const std::wstring widePath = tools3000::core::WinUtils::utf8ToWstring(result.filePath);
        auto pngBytes = makeSharedPngBytes(std::move(sharedPngBytes));
        if (!enqueueClipboardCopy(*image, widePath, &region, 0, 0, pngBytes, nullptr)) {
            LOG_WARN("复制到剪贴板任务提交失败");
        }
    }

    // 非 PNG 格式在复制到剪贴板后再编码落盘
    if (options.saveToFile && options.format != ImageFormat::PNG) {
        auto encoded = encodeImage(*image, options.format, options.quality);
        if (!encoded.empty()) {
            std::string path = options.savePath.empty()
                ? generateSavePath(options.format)
                : options.savePath;
            result.filePath = saveToFile(encoded, path, options.format, /*flushToDisk=*/false);
            if (!result.filePath.empty()) {
                LOG_INFO("截图已保存: path={}, size={}KB", result.filePath, encoded.size() / 1024);
            }
        }
    }

    result.success = true;
    LOG_INFO("截图完成: {}x{}, format={}", result.imageWidth, result.imageHeight,
             formatExtension(options.format));

    return result;
}

// ─────────────────────────────────────────────────────────────────────────────
// 统一屏幕截取策略（加速后端 + 降级方案）
// ─────────────────────────────────────────────────────────────────────────────

std::unique_ptr<cv::Mat> ScreenCapture::captureScreen(const CaptureRegion& region) {
    auto backend = createCaptureBackend();
    std::string backendError;
    if (backend && backend->initialize(region, backendError)) {
        CaptureFrameView frame;
        if (backend->capture(frame, backendError) && frame.data && frame.width > 0 && frame.height > 0) {
            if (m_activeOptions.includeCursor) {
                CursorOverlay cursorOverlay;
                cursorOverlay.applyPermanent(frame, region, true);
            }
            auto mat = std::make_unique<cv::Mat>();
            if (frame.format == CapturePixelFormat::Bgr24) {
                *mat = cv::Mat(frame.height, frame.width, CV_8UC3, frame.data, frame.stride).clone();
            } else {
                cv::Mat bgra(frame.height, frame.width, CV_8UC4, frame.data, frame.stride);
                cv::cvtColor(bgra, *mat, cv::COLOR_BGRA2BGR);
            }
            backend->releaseFrame();
            backend->shutdown();
            return mat;
        }
        backend->releaseFrame();
        backend->shutdown();
    }
    return captureScreenBitBlt(region);
}

// ─────────────────────────────────────────────────────────────────────────────
// BitBlt 屏幕截取
// ─────────────────────────────────────────────────────────────────────────────

std::unique_ptr<cv::Mat> ScreenCapture::captureScreenBitBlt(const CaptureRegion& region) {
    struct GdiCaptureGuard {
        HDC screen = nullptr;
        HDC memory = nullptr;
        HBITMAP bitmap = nullptr;
        HGDIOBJ previous = nullptr;
        ~GdiCaptureGuard() {
            if (memory && previous && previous != HGDI_ERROR) SelectObject(memory, previous);
            if (bitmap) DeleteObject(bitmap);
            if (memory) DeleteDC(memory);
            if (screen) ReleaseDC(nullptr, screen);
        }
    } resources;

    resources.screen = GetDC(nullptr);
    if (!resources.screen) {
        LOG_ERROR("获取屏幕 DC 失败, error={}", GetLastError());
        return nullptr;
    }
    resources.memory = CreateCompatibleDC(resources.screen);
    if (!resources.memory) {
        LOG_ERROR("创建截图内存 DC 失败, error={}", GetLastError());
        return nullptr;
    }

    BITMAPINFO bitmapInfo{};
    bitmapInfo.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    bitmapInfo.bmiHeader.biWidth = region.width;
    bitmapInfo.bmiHeader.biHeight = -region.height; // top-down，避免后续翻转
    bitmapInfo.bmiHeader.biPlanes = 1;
    bitmapInfo.bmiHeader.biBitCount = 24;           // 直接得到 OpenCV BGR
    bitmapInfo.bmiHeader.biCompression = BI_RGB;
    void* pixels = nullptr;
    resources.bitmap = CreateDIBSection(
        resources.screen, &bitmapInfo, DIB_RGB_COLORS, &pixels, nullptr, 0);
    if (!resources.bitmap || !pixels) {
        LOG_ERROR("创建截图 DIBSection 失败, error={}", GetLastError());
        return nullptr;
    }
    resources.previous = SelectObject(resources.memory, resources.bitmap);
    if (!resources.previous || resources.previous == HGDI_ERROR) {
        LOG_ERROR("选择截图位图失败, error={}", GetLastError());
        return nullptr;
    }

    // BitBlt 截取屏幕区域
    BOOL ok = BitBlt(resources.memory, 0, 0, region.width, region.height,
                     resources.screen, region.x, region.y, SRCCOPY | CAPTUREBLT);

    if (!ok) {
        LOG_ERROR("BitBlt 失败, error={}", GetLastError());
        return nullptr;
    }

    // DIBSection 已经是顶向 BGR。由于位图内存随 HBITMAP 销毁，返回前仅需
    // 一次紧凑 clone；相比旧路径省去 32 位临时图和 BGRA→BGR 颜色转换。
    const size_t stride = (static_cast<size_t>(region.width) * 3U + 3U) & ~size_t{3U};
    const cv::Mat dibView(region.height, region.width, CV_8UC3, pixels, stride);
    auto image = std::make_unique<cv::Mat>(dibView.clone());

    if (m_activeOptions.includeCursor && image && !image->empty()) {
        CaptureFrameView frameView;
        frameView.data = image->data;
        frameView.width = image->cols;
        frameView.height = image->rows;
        frameView.stride = static_cast<int>(image->step[0]);
        frameView.format = CapturePixelFormat::Bgr24;
        CursorOverlay cursorOverlay;
        cursorOverlay.applyPermanent(frameView, region, true);
    }

    return image;
}

// ─────────────────────────────────────────────────────────────────────────────
// 图像编码
// ─────────────────────────────────────────────────────────────────────────────

std::vector<uint8_t> ScreenCapture::encodeImage(const cv::Mat& image, ImageFormat format, int quality) {
    std::vector<uint8_t> buffer;
    std::vector<int> params;

    switch (format) {
        case ImageFormat::PNG:
            // 无损极速压缩级别 1：比默认 level 6 快 3~5 倍，大幅压缩首次截图完成到剪贴板/落盘的同步延迟
            params = { cv::IMWRITE_PNG_COMPRESSION, 1 };
            cv::imencode(".png", image, buffer, params);
            break;

        case ImageFormat::JPEG:
            params = { cv::IMWRITE_JPEG_QUALITY, quality };
            cv::imencode(".jpg", image, buffer, params);
            break;

        case ImageFormat::WebP:
            params = { cv::IMWRITE_WEBP_QUALITY, quality };
            cv::imencode(".webp", image, buffer, params);
            break;

        case ImageFormat::BMP:
            cv::imencode(".bmp", image, buffer);
            break;
    }

    return buffer;
}

// ─────────────────────────────────────────────────────────────────────────────
// 剪贴板
// ─────────────────────────────────────────────────────────────────────────────

bool ScreenCapture::copyToClipboard(const cv::Mat& image,
                                    const std::wstring& filePath,
                                    const CaptureRegion* sourceRegion,
                                    int padX,
                                    int padY,
                                    const std::vector<uint8_t>* preEncodedPng) {
    return ClipboardUtils::copyImageToClipboard(image, filePath, nullptr, sourceRegion, padX, padY, preEncodedPng);
}

// ─────────────────────────────────────────────────────────────────────────────
// 文件操作
// ─────────────────────────────────────────────────────────────────────────────

std::string ScreenCapture::saveToFile(const std::vector<uint8_t>& data, 
                                       const std::string& path,
                                       [[maybe_unused]] ImageFormat format,
                                       bool flushToDisk) {
    try {
        if (data.empty() || path.empty()) {
            LOG_ERROR("保存截图失败: 数据或路径为空");
            return "";
        }
        // 确保目录存在
        const auto widePath = tools3000::core::WinUtils::utf8ToWstring(path);
        auto dir = std::filesystem::path(widePath).parent_path();
        if (!dir.empty()) {
            std::error_code ec;
            std::filesystem::create_directories(dir, ec);
            if (ec) {
                LOG_ERROR("无法创建截图保存目录: path={}, error={}", path, ec.message());
                return "";
            }
        }

        if (!tools3000::common::atomicWriteBinaryFileWithFlush(widePath, data.data(), data.size(), flushToDisk)) {
            LOG_ERROR("原子写入或刷新截图文件失败: {}", path);
            return "";
        }

        return path;
    } catch (const std::exception& e) {
        LOG_ERROR("保存截图失败: {}", e.what());
        return "";
    }
}

std::string ScreenCapture::saveCapturedImage(const cv::Mat& image,
                                             ImageFormat format,
                                             int quality,
                                             const std::string& explicitPath,
                                             bool applyGlobalWatermark) {
    if (image.empty()) {
        return "";
    }
    const cv::Mat deliverable = applyGlobalWatermark
        ? WatermarkRenderer::applyGlobalCaptureWatermarkIfEnabled(image)
        : image;
    const auto encoded = encodeImage(deliverable, format, std::clamp(quality, 1, 100));
    if (encoded.empty()) {
        return "";
    }
    const std::string targetPath = explicitPath.empty()
        ? generateSavePath(format)
        : explicitPath;
    return saveToFile(encoded, targetPath, format);
}

std::string ScreenCapture::generateSavePath(ImageFormat format) const {
    auto now = std::chrono::system_clock::now();
    auto time_t = std::chrono::system_clock::to_time_t(now);
    auto ms = std::chrono::duration_cast<std::chrono::milliseconds>(
        now.time_since_epoch()) % 1000;

    std::tm localTime{};
    localtime_s(&localTime, &time_t);

    std::ostringstream oss;
    oss << "乾坤_"
        << std::put_time(&localTime, "%Y%m%d_%H%M%S")
        << "_" << std::setfill('0') << std::setw(3) << ms.count()
        << "." << formatExtension(format);

    // 优先使用用户在设置中配置的截图保存目录；为空时自动回退至默认 Screenshots 目录
    auto& config = tools3000::core::ConfigManager::instance();
    const std::string configuredDir = config.get<std::string>("/capture/saveDirectory", "");
    const std::string legacyDir = config.get<std::string>("/capture/savePath", "");
    const std::filesystem::path saveDir = resolveCaptureSaveDirectoryPath(
        configuredDir, legacyDir, tools3000::core::WinUtils::getAppDataDirectory());
    return tools3000::core::WinUtils::wstringToUtf8(
        joinUtf8FileName(saveDir, oss.str()).wstring());
}

std::string ScreenCapture::formatExtension(ImageFormat format) {
    switch (format) {
        case ImageFormat::PNG:  return "png";
        case ImageFormat::JPEG: return "jpg";
        case ImageFormat::WebP: return "webp";
        case ImageFormat::BMP:  return "bmp";
        default: return "png";
    }
}

}  // namespace tools3000::capture
