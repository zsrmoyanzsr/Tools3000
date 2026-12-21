#include "search/GhostDownloadBridge.h"

#include "core/utils/WinUtils.h"

#include <windows.h>
#include <shellapi.h>

#include <algorithm>
#include <filesystem>
#include <string>
#include <vector>

namespace tools3000::search {
namespace {

struct LocatedGhost {
    std::wstring ghd;
    std::wstring gui;
};

bool fileExists(const std::wstring& path) {
    if (path.empty()) return false;
    const DWORD attrs = GetFileAttributesW(path.c_str());
    return attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_DIRECTORY) == 0;
}

std::wstring trimTrailingSlash(std::wstring path) {
    while (!path.empty() && (path.back() == L'\\' || path.back() == L'/')) path.pop_back();
    return path;
}

bool containsGhostName(const std::wstring& displayName) {
    std::wstring lower = displayName;
    for (wchar_t& ch : lower) {
        if (ch >= L'A' && ch <= L'Z') ch = static_cast<wchar_t>(ch - L'A' + L'a');
    }
    return lower.find(L"ghost downloader") != std::wstring::npos ||
           lower.find(L"ghost-downloader") != std::wstring::npos;
}

std::wstring readRegString(HKEY key, const wchar_t* name) {
    DWORD type = 0;
    DWORD bytes = 0;
    if (RegQueryValueExW(key, name, nullptr, &type, nullptr, &bytes) != ERROR_SUCCESS ||
        (type != REG_SZ && type != REG_EXPAND_SZ) ||
        bytes < sizeof(wchar_t) ||
        bytes > 4096) {
        return {};
    }
    std::wstring value(bytes / sizeof(wchar_t), L'\0');
    if (RegQueryValueExW(key, name, nullptr, &type, reinterpret_cast<BYTE*>(value.data()), &bytes) != ERROR_SUCCESS) {
        return {};
    }
    const size_t end = value.find(L'\0');
    if (end != std::wstring::npos) value.resize(end);
    if (type == REG_EXPAND_SZ) {
        wchar_t expanded[4096]{};
        if (ExpandEnvironmentStringsW(value.c_str(), expanded, 4096) > 0) return expanded;
    }
    return value;
}

void considerInstallDir(const std::wstring& directory, LocatedGhost& located) {
    const std::wstring base = trimTrailingSlash(directory);
    if (base.empty()) return;
    const std::wstring ghd = base + L"\\bin\\ghd.exe";
    const std::wstring ghdBeside = base + L"\\ghd.exe";
    const std::wstring gui = base + L"\\Ghost-Downloader-3.exe";
    if (located.ghd.empty() && fileExists(ghd)) located.ghd = ghd;
    if (located.ghd.empty() && fileExists(ghdBeside)) located.ghd = ghdBeside;
    if (located.gui.empty() && fileExists(gui)) located.gui = gui;
}

void scanUninstallHive(HKEY hive, const wchar_t* subkey, LocatedGhost& located) {
    HKEY root = nullptr;
    if (RegOpenKeyExW(hive, subkey, 0, KEY_READ, &root) != ERROR_SUCCESS) return;
    for (DWORD index = 0; index < 512 && (located.ghd.empty() || located.gui.empty()); ++index) {
        wchar_t childName[256]{};
        DWORD childLen = 255;
        if (RegEnumKeyExW(root, index, childName, &childLen, nullptr, nullptr, nullptr, nullptr) != ERROR_SUCCESS) {
            break;
        }
        HKEY child = nullptr;
        if (RegOpenKeyExW(root, childName, 0, KEY_READ, &child) != ERROR_SUCCESS) continue;
        const std::wstring display = readRegString(child, L"DisplayName");
        if (containsGhostName(display)) {
            considerInstallDir(readRegString(child, L"InstallLocation"), located);
            const std::wstring icon = readRegString(child, L"DisplayIcon");
            if (!icon.empty()) {
                considerInstallDir(std::filesystem::path(icon).parent_path().wstring(), located);
            }
        }
        RegCloseKey(child);
    }
    RegCloseKey(root);
}

LocatedGhost locateGhost() {
    LocatedGhost located;
    wchar_t found[MAX_PATH]{};
    if (SearchPathW(nullptr, L"ghd.exe", nullptr, MAX_PATH, found, nullptr) > 0 && fileExists(found)) {
        located.ghd = found;
    }
    const wchar_t* uninstallKeys[] = {
        L"Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
        L"Software\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\Uninstall",
    };
    for (const wchar_t* key : uninstallKeys) {
        scanUninstallHive(HKEY_CURRENT_USER, key, located);
        scanUninstallHive(HKEY_LOCAL_MACHINE, key, located);
    }
    return located;
}

std::string drainPipe(HANDLE pipe) {
    std::string out;
    char buffer[1024];
    DWORD available = 0;
    while (out.size() < 65536 &&
           PeekNamedPipe(pipe, nullptr, 0, nullptr, &available, nullptr) &&
           available > 0) {
        const DWORD want = (std::min<DWORD>)(available, sizeof(buffer));
        DWORD read = 0;
        if (!ReadFile(pipe, buffer, want, &read, nullptr) || read == 0) break;
        out.append(buffer, buffer + read);
    }
    return out;
}

std::string taskIdFromStdout(const std::string& stdoutText) {
    const auto start = stdoutText.find('{');
    const auto end = stdoutText.rfind('}');
    if (start == std::string::npos || end == std::string::npos || end < start) return {};
    try {
        const auto json = nlohmann::json::parse(stdoutText.substr(start, end - start + 1));
        if (!json.contains("result") || !json["result"].is_array() || json["result"].empty()) return {};
        return json["result"][0].value("taskId", "");
    } catch (...) {
        return {};
    }
}

GhostAddOutcome runGhd(const std::wstring& ghd, const std::wstring& url) {
    SECURITY_ATTRIBUTES security{};
    security.nLength = sizeof(security);
    security.bInheritHandle = TRUE;
    HANDLE readPipe = nullptr;
    HANDLE writePipe = nullptr;
    if (!CreatePipe(&readPipe, &writePipe, &security, 0)) {
        return {false, true, {}, "无法创建 Ghost Downloader 输出管道"};
    }
    SetHandleInformation(readPipe, HANDLE_FLAG_INHERIT, 0);

    HANDLE nulInput = CreateFileW(
        L"NUL", GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, &security, OPEN_EXISTING, 0, nullptr);
    STARTUPINFOW startup{};
    startup.cb = sizeof(startup);
    startup.dwFlags = STARTF_USESTDHANDLES | STARTF_USESHOWWINDOW;
    startup.wShowWindow = SW_HIDE;
    startup.hStdInput = nulInput == INVALID_HANDLE_VALUE ? nullptr : nulInput;
    startup.hStdOutput = writePipe;
    startup.hStdError = writePipe;
    PROCESS_INFORMATION process{};

    const std::wstring command = L"\"" + ghd + L"\" add \"" + url + L"\"";
    std::vector<wchar_t> mutableCommand(command.begin(), command.end());
    mutableCommand.push_back(L'\0');
    const std::wstring cwd = std::filesystem::path(ghd).parent_path().wstring();
    const BOOL created = CreateProcessW(
        ghd.c_str(),
        mutableCommand.data(),
        nullptr,
        nullptr,
        TRUE,
        CREATE_NO_WINDOW,
        nullptr,
        cwd.empty() ? nullptr : cwd.c_str(),
        &startup,
        &process);
    CloseHandle(writePipe);
    if (nulInput != INVALID_HANDLE_VALUE) CloseHandle(nulInput);
    if (!created) {
        CloseHandle(readPipe);
        return {false, true, {}, "找到了 ghd.exe，但没有启动成功"};
    }

    std::string stdoutText;
    const ULONGLONG startedAt = GetTickCount64();
    DWORD wait = WAIT_TIMEOUT;
    while (GetTickCount64() - startedAt < 20000) {
        stdoutText += drainPipe(readPipe);
        wait = WaitForSingleObject(process.hProcess, 50);
        if (wait == WAIT_OBJECT_0) {
            stdoutText += drainPipe(readPipe);
            break;
        }
    }
    DWORD exitCode = 1;
    GetExitCodeProcess(process.hProcess, &exitCode);
    if (wait != WAIT_OBJECT_0) {
        TerminateProcess(process.hProcess, 1);
        CloseHandle(readPipe);
        CloseHandle(process.hThread);
        CloseHandle(process.hProcess);
        return {false, true, {}, "Ghost Downloader 没有在 20 秒内返回，任务可能仍在添加"};
    }
    CloseHandle(readPipe);
    CloseHandle(process.hThread);
    CloseHandle(process.hProcess);

    const std::string taskId = taskIdFromStdout(stdoutText);
    if (exitCode == 0) {
        GhostAddOutcome outcome;
        outcome.ok = true;
        outcome.found = true;
        outcome.taskId = taskId;
        outcome.message = taskId.empty()
            ? "已交给 Ghost Downloader"
            : "已交给 Ghost Downloader：" + taskId;
        return outcome;
    }
    return {false, true, taskId, "Ghost Downloader 没有接受这个地址"};
}

GhostAddOutcome openGui(const std::wstring& gui, const std::wstring& url) {
    SHELLEXECUTEINFOW info{};
    info.cbSize = sizeof(info);
    info.fMask = SEE_MASK_FLAG_NO_UI | SEE_MASK_NOCLOSEPROCESS;
    info.lpFile = gui.c_str();
    info.lpParameters = url.c_str();
    info.nShow = SW_SHOWNORMAL;
    if (!ShellExecuteExW(&info)) {
        return {false, true, {}, "找到了 Ghost Downloader，但没有打开成功"};
    }
    if (info.hProcess) CloseHandle(info.hProcess);
    return {true, true, {}, "已打开 Ghost Downloader"};
}

}  // namespace

nlohmann::json makeGhostDownloadResult(const std::string& url, bool preferChinese) {
    return {
        {"name", preferChinese ? "用 Ghost Downloader 下载" : "Download with Ghost Downloader"},
        {"path", url},
        {"directory", "Ghost Downloader"},
        {"extension", ""},
        {"isDirectory", false},
        {"size", 0},
        {"resultType", "download"},
        {"iconHint", "download"},
        {"launcherScore", 5000},
        {"score", 5000},
        {"matchRank", 5000},
        {"topHitPinned", true},
        {"runCount", 0},
        {"frecencyScore", 0.0}
    };
}

GhostAddOutcome addGhostDownload(const std::string& url) {
    if (!isDownloadableUrl(url)) {
        return {false, false, {}, "这个地址不能交给 Ghost Downloader"};
    }
    const LocatedGhost located = locateGhost();
    const std::wstring wideUrl = tools3000::core::WinUtils::utf8ToWstring(url);
    if (!located.ghd.empty()) return runGhd(located.ghd, wideUrl);
    if (!located.gui.empty()) return openGui(located.gui, wideUrl);
    return {
        false,
        false,
        {},
        "没找到 Ghost Downloader。请先安装它，并在设置里启用命令行工具 ghd"
    };
}

}  // namespace tools3000::search
