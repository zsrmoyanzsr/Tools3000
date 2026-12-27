// ─────────────────────────────────────────────────────────────────────────────
// test_qiankun_preview.inc — Qiankun 统一内置预览引擎测试
// 覆盖: 文本编码/二进制/截断、Markdown TOC、图片尺寸、CSV/TSV 表格、
//       压缩包 JSON、DOCX/PPTX/XLSX/EPUB/RTF、PDF 渲染与缓存、媒体元数据
// ─────────────────────────────────────────────────────────────────────────────

namespace qiankun_preview_test {

void writeBytes(const std::filesystem::path& path, const std::vector<uint8_t>& bytes) {
    std::ofstream f(path, std::ios::binary | std::ios::trunc);
    f.write(reinterpret_cast<const char*>(bytes.data()),
            static_cast<std::streamsize>(bytes.size()));
}

void writeText(const std::filesystem::path& path, const std::string& text) {
    writeBytes(path, std::vector<uint8_t>(text.begin(), text.end()));
}

std::string toUtf8Path(const std::filesystem::path& path) {
    return tools3000::core::WinUtils::pathToUtf8(path);
}

std::vector<uint8_t> makeBmp24(uint32_t w, uint32_t h) {
    const uint32_t rowStride = ((w * 3u + 3u) / 4u) * 4u;
    const uint32_t pixelBytes = rowStride * h;
    std::vector<uint8_t> bmp(54 + pixelBytes, 0);
    auto le16 = [&](size_t off, uint16_t v) {
        bmp[off] = static_cast<uint8_t>(v & 0xFFu);
        bmp[off + 1] = static_cast<uint8_t>((v >> 8) & 0xFFu);
    };
    auto le32 = [&](size_t off, uint32_t v) {
        bmp[off] = static_cast<uint8_t>(v & 0xFFu);
        bmp[off + 1] = static_cast<uint8_t>((v >> 8) & 0xFFu);
        bmp[off + 2] = static_cast<uint8_t>((v >> 16) & 0xFFu);
        bmp[off + 3] = static_cast<uint8_t>((v >> 24) & 0xFFu);
    };
    bmp[0] = 'B';
    bmp[1] = 'M';
    le32(2, 54u + pixelBytes);
    le32(10, 54u);
    le32(14, 40u);
    le32(18, w);
    le32(22, h);
    le16(26, 1u);
    le16(28, 24u);
    le32(30, 0u);
    le32(34, pixelBytes);
    le32(38, 2835u);
    le32(42, 2835u);
    for (uint32_t y = 0; y < h; ++y) {
        for (uint32_t x = 0; x < w; ++x) {
            const size_t off = 54 + static_cast<size_t>(y) * rowStride + static_cast<size_t>(x) * 3u;
            bmp[off] = 0x40;
            bmp[off + 1] = 0x80;
            bmp[off + 2] = 0xC0;
        }
    }
    return bmp;
}

void writeMinimalTwoPagePdf(const std::filesystem::path& pdfPath) {
    std::string pdf = "%PDF-1.4\n";
    std::vector<size_t> offsets(7, 0);
    offsets[1] = pdf.size();
    pdf += "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n";
    offsets[2] = pdf.size();
    pdf += "2 0 obj\n<< /Type /Pages /Kids [3 0 R 5 0 R] /Count 2 >>\nendobj\n";
    offsets[3] = pdf.size();
    pdf += "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 180] /Contents 4 0 R >>\nendobj\n";
    const std::string stream1 = "0.8 0.2 0.2 rg 24 24 252 132 re f\n";
    offsets[4] = pdf.size();
    pdf += "4 0 obj\n<< /Length " + std::to_string(stream1.size()) + " >>\nstream\n" +
           stream1 + "endstream\nendobj\n";
    offsets[5] = pdf.size();
    pdf += "5 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 180] /Contents 6 0 R >>\nendobj\n";
    const std::string stream2 = "0.2 0.2 0.8 rg 24 24 252 132 re f\n";
    offsets[6] = pdf.size();
    pdf += "6 0 obj\n<< /Length " + std::to_string(stream2.size()) + " >>\nstream\n" +
           stream2 + "endstream\nendobj\n";
    const size_t xrefPos = pdf.size();
    pdf += "xref\n0 7\n0000000000 65535 f \n";
    for (size_t i = 1; i <= 6; ++i) {
        char line[32]{};
        std::snprintf(line, sizeof(line), "%010zu 00000 n \n", offsets[i]);
        pdf += line;
    }
    pdf += "trailer\n<< /Size 7 /Root 1 0 R >>\nstartxref\n" +
           std::to_string(xrefPos) + "\n%%EOF\n";
    writeText(pdfPath, pdf);
}

}  // namespace qiankun_preview_test

TEST(QiankunPreviewTest, TextEncodingsBinaryAndMaxChars) {
    using tools3000::core::getQiankunPreview;
    using namespace qiankun_preview_test;

    std::error_code ec;
    const auto dir = std::filesystem::temp_directory_path() /
        (L"Tools3000_QiankunPreview_Text_" + std::to_wstring(GetCurrentProcessId()));
    std::filesystem::remove_all(dir, ec);
    std::filesystem::create_directories(dir, ec);

    // 1. UTF-8 BOM + 中文
    const auto utf8Path = dir / L"中文笔记.txt";
    std::vector<uint8_t> utf8Bytes = {0xEF, 0xBB, 0xBF};
    const std::string body = "你好，Qiankun\nline 2";
    utf8Bytes.insert(utf8Bytes.end(), body.begin(), body.end());
    writeBytes(utf8Path, utf8Bytes);

    auto r = getQiankunPreview(toUtf8Path(utf8Path));
    ASSERT_TRUE(r.value("success", false)) << r.value("error", "");
    EXPECT_EQ(r.value("kind", ""), "text");
    EXPECT_EQ(r.value("text", ""), body);
    EXPECT_EQ(r.value("title", ""), "中文笔记.txt");
    EXPECT_EQ(r.value("path", ""), toUtf8Path(utf8Path));
    EXPECT_TRUE(r.value("markdown", std::string("sentinel")).empty());
    EXPECT_EQ(r.value("size", std::uint64_t{0}), static_cast<std::uint64_t>(utf8Bytes.size()));
    EXPECT_TRUE(r["toc"].is_array());
    EXPECT_TRUE(r["image"].is_null());
    EXPECT_TRUE(r["pdf"].is_null());
    EXPECT_TRUE(r["archive"].is_null());
    EXPECT_TRUE(r["media"].is_null());
    EXPECT_TRUE(r["table"].is_null());
    EXPECT_TRUE(r["office"].is_null());

    // 2. UTF-16 LE BOM
    const auto utf16Path = dir / L"utf16.txt";
    const std::wstring wideText = L"Hello 世界";
    std::vector<uint8_t> utf16Bytes = {0xFF, 0xFE};
    for (const wchar_t ch : wideText) {
        utf16Bytes.push_back(static_cast<uint8_t>(ch & 0xFF));
        utf16Bytes.push_back(static_cast<uint8_t>((ch >> 8) & 0xFF));
    }
    writeBytes(utf16Path, utf16Bytes);
    r = getQiankunPreview(toUtf8Path(utf16Path));
    ASSERT_TRUE(r.value("success", false)) << r.value("error", "");
    EXPECT_EQ(r.value("text", ""), "Hello 世界");

    // 3. GBK 回退
    const auto gbkPath = dir / L"gbk.txt";
    writeBytes(gbkPath, {'A', ',', 0xD4, 0xC6, 0xC4, 0xCF});
    r = getQiankunPreview(toUtf8Path(gbkPath));
    ASSERT_TRUE(r.value("success", false)) << r.value("error", "");
    EXPECT_EQ(r.value("text", ""), "A,云南");

    // 4. 二进制探测：伪装成 .txt 的 PNG 必须拒绝
    const auto binaryPath = dir / L"binary.txt";
    writeBytes(binaryPath, {0x89, 'P', 'N', 'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00});
    r = getQiankunPreview(toUtf8Path(binaryPath));
    EXPECT_FALSE(r.value("success", true));
    EXPECT_FALSE(r.value("error", "").empty());

    // 5. maxChars 截断
    const auto longPath = dir / L"long.txt";
    writeText(longPath, std::string(50, 'x'));
    r = getQiankunPreview(toUtf8Path(longPath), 0, 10);
    ASSERT_TRUE(r.value("success", false));
    EXPECT_EQ(r.value("text", ""), std::string(10, 'x'));

    // 6. 不存在文件：固定字段完整，返回可读错误
    r = getQiankunPreview(toUtf8Path(dir / L"missing.txt"));
    EXPECT_FALSE(r.value("success", true));
    EXPECT_FALSE(r.value("error", "").empty());
    for (const char* key : {"success", "error", "kind", "title", "path", "mime", "size",
                            "text", "markdown", "toc", "image", "pdf", "archive",
                            "media", "table", "office"}) {
        EXPECT_TRUE(r.contains(key)) << key;
    }

    // 7. 未知扩展名可读文本可嗅探为 text
    const auto unknownPath = dir / L"README_NOEXT";
    writeText(unknownPath, "plain readable text");
    r = getQiankunPreview(toUtf8Path(unknownPath));
    ASSERT_TRUE(r.value("success", false)) << r.value("error", "");
    EXPECT_EQ(r.value("kind", ""), "text");
    EXPECT_EQ(r.value("text", ""), "plain readable text");

    std::filesystem::remove_all(dir, ec);
}

TEST(QiankunPreviewTest, MarkdownTocSkipsFencedCode) {
    using tools3000::core::getQiankunPreview;
    using namespace qiankun_preview_test;

    std::error_code ec;
    const auto dir = std::filesystem::temp_directory_path() /
        (L"Tools3000_QiankunPreview_Md_" + std::to_wstring(GetCurrentProcessId()));
    std::filesystem::remove_all(dir, ec);
    std::filesystem::create_directories(dir, ec);

    const auto mdPath = dir / L"readme.md";
    writeText(mdPath,
        "# 标题\n"
        "intro\n"
        "## Section A ##\n"
        "```\n"
        "# not a heading\n"
        "```\n"
        "### Deep\n");

    const auto r = getQiankunPreview(toUtf8Path(mdPath));
    ASSERT_TRUE(r.value("success", false)) << r.value("error", "");
    EXPECT_EQ(r.value("kind", ""), "markdown");
    EXPECT_EQ(r.value("markdown", std::string()), r.value("text", std::string()));
    EXPECT_NE(r.value("markdown", std::string()).find("# 标题"), std::string::npos);
    EXPECT_NE(r.value("text", "").find("# 标题"), std::string::npos);

    const auto& toc = r["toc"];
    ASSERT_EQ(toc.size(), 3u);
    EXPECT_EQ(toc[0]["level"].get<int>(), 1);
    EXPECT_EQ(toc[0]["title"].get<std::string>(), "标题");
    EXPECT_EQ(toc[0]["line"].get<int>(), 1);
    EXPECT_EQ(toc[1]["level"].get<int>(), 2);
    EXPECT_EQ(toc[1]["title"].get<std::string>(), "Section A");
    EXPECT_EQ(toc[1]["line"].get<int>(), 3);
    EXPECT_EQ(toc[2]["level"].get<int>(), 3);
    EXPECT_EQ(toc[2]["title"].get<std::string>(), "Deep");
    EXPECT_EQ(toc[2]["line"].get<int>(), 7);

    std::filesystem::remove_all(dir, ec);
}

TEST(QiankunPreviewTest, ImageDimensionsAndInvalidImage) {
    using tools3000::core::getQiankunPreview;
    using namespace qiankun_preview_test;

    std::error_code ec;
    const auto dir = std::filesystem::temp_directory_path() /
        (L"Tools3000_QiankunPreview_Img_" + std::to_wstring(GetCurrentProcessId()));
    std::filesystem::remove_all(dir, ec);
    std::filesystem::create_directories(dir, ec);

    const auto bmpPath = dir / L"tiny.bmp";
    const std::vector<uint8_t> bmp = makeBmp24(32, 20);
    writeBytes(bmpPath, bmp);

    auto r = getQiankunPreview(toUtf8Path(bmpPath));
    ASSERT_TRUE(r.value("success", false)) << r.value("error", "");
    EXPECT_EQ(r.value("kind", ""), "image");
    ASSERT_TRUE(r["image"].is_object());
    EXPECT_EQ(r["image"]["width"].get<int>(), 32);
    EXPECT_EQ(r["image"]["height"].get<int>(), 20);
    EXPECT_EQ(r["path"].get<std::string>(), toUtf8Path(bmpPath));
    EXPECT_EQ(r.value("size", std::uint64_t{0}), static_cast<std::uint64_t>(bmp.size()));
    // 大图不得以 base64 塞入 JSON
    EXPECT_EQ(r.dump().find("base64"), std::string::npos);

    const auto badPath = dir / L"bad.png";
    writeText(badPath, "not an image");
    r = getQiankunPreview(toUtf8Path(badPath));
    EXPECT_FALSE(r.value("success", true));
    EXPECT_FALSE(r.value("error", "").empty());
    EXPECT_EQ(r.value("kind", ""), "image");

    std::filesystem::remove_all(dir, ec);
}

TEST(QiankunPreviewTest, CsvAndTsvTablesWithLimits) {
    using tools3000::core::getQiankunPreview;
    using namespace qiankun_preview_test;

    std::error_code ec;
    const auto dir = std::filesystem::temp_directory_path() /
        (L"Tools3000_QiankunPreview_Csv_" + std::to_wstring(GetCurrentProcessId()));
    std::filesystem::remove_all(dir, ec);
    std::filesystem::create_directories(dir, ec);

    const auto csvPath = dir / L"people.csv";
    writeText(csvPath,
        "name,age,city\r\n"
        "\"Doe, \"\"John\"\"\",30,\"New York\"\r\n"
        "张三,28,昆明\r\n");
    auto r = getQiankunPreview(toUtf8Path(csvPath));
    ASSERT_TRUE(r.value("success", false)) << r.value("error", "");
    EXPECT_EQ(r.value("kind", ""), "office");
    ASSERT_TRUE(r["table"].is_object());
    const auto& t = r["table"];
    EXPECT_EQ(t["sheetName"].get<std::string>(), "people");
    ASSERT_EQ(t["headers"].size(), 3u);
    EXPECT_EQ(t["headers"][0].get<std::string>(), "name");
    EXPECT_EQ(t["headers"][1].get<std::string>(), "age");
    EXPECT_EQ(t["headers"][2].get<std::string>(), "city");
    ASSERT_EQ(t["rows"].size(), 2u);
    EXPECT_EQ(t["rows"][0][0].get<std::string>(), "Doe, \"John\"");
    EXPECT_EQ(t["rows"][0][1].get<std::string>(), "30");
    EXPECT_EQ(t["rows"][0][2].get<std::string>(), "New York");
    EXPECT_EQ(t["rows"][1][0].get<std::string>(), "张三");
    EXPECT_EQ(t["totalRows"].get<int>(), 2);
    EXPECT_FALSE(t["truncated"].get<bool>());
    EXPECT_EQ(r["office"]["format"].get<std::string>(), "csv");

    // 行数上限：250 行数据只保留 200 行并标记 truncated
    std::string bigCsv = "id,val\n";
    for (int i = 0; i < 250; ++i) {
        bigCsv += std::to_string(i) + ",v" + std::to_string(i) + "\n";
    }
    const auto bigPath = dir / L"big.csv";
    writeText(bigPath, bigCsv);
    r = getQiankunPreview(toUtf8Path(bigPath));
    ASSERT_TRUE(r.value("success", false));
    EXPECT_EQ(r["table"]["rows"].size(), 200u);
    EXPECT_EQ(r["table"]["totalRows"].get<int>(), 250);
    EXPECT_TRUE(r["table"]["truncated"].get<bool>());

    // TSV
    const auto tsvPath = dir / L"data.tsv";
    writeText(tsvPath, "a\tb\n1\t2\n");
    r = getQiankunPreview(toUtf8Path(tsvPath));
    ASSERT_TRUE(r.value("success", false));
    EXPECT_EQ(r["table"]["headers"].size(), 2u);
    EXPECT_EQ(r["table"]["headers"][1].get<std::string>(), "b");
    EXPECT_EQ(r["table"]["rows"][0][1].get<std::string>(), "2");
    EXPECT_EQ(r["office"]["format"].get<std::string>(), "tsv");

    std::filesystem::remove_all(dir, ec);
}

TEST(QiankunPreviewTest, ArchivePreviewJson) {
    using tools3000::core::getQiankunPreview;
    using namespace qiankun_preview_test;

    std::error_code ec;
    const auto dir = std::filesystem::temp_directory_path() /
        (L"Tools3000_QiankunPreview_Zip_" + std::to_wstring(GetCurrentProcessId()));
    std::filesystem::remove_all(dir, ec);
    std::filesystem::create_directories(dir, ec);

    const auto zipPath = dir / L"sample.zip";
    writeMinimalDeflatedZip(zipPath, {
        {"a.txt", "hello"},
        {"sub/b.txt", "world"},
        {"empty/", ""},
    });

    const auto r = getQiankunPreview(toUtf8Path(zipPath));
    ASSERT_TRUE(r.value("success", false)) << r.value("error", "");
    EXPECT_EQ(r.value("kind", ""), "archive");
    ASSERT_TRUE(r["archive"].is_object());
    const auto& a = r["archive"];
    EXPECT_EQ(a["format"].get<std::string>(), "ZIP");
    EXPECT_EQ(a["totalEntries"].get<std::uint64_t>(), 3ull);
    EXPECT_EQ(a["totalFiles"].get<std::uint64_t>(), 2ull);
    EXPECT_EQ(a["totalFolders"].get<std::uint64_t>(), 1ull);
    EXPECT_EQ(a["totalUncompressedBytes"].get<std::uint64_t>(), 10ull);
    EXPECT_FALSE(a["truncated"].get<bool>());
    ASSERT_EQ(a["entries"].size(), 3u);
    bool foundDir = false;
    for (const auto& e : a["entries"]) {
        EXPECT_TRUE(e.contains("path"));
        EXPECT_TRUE(e.contains("isDirectory"));
        EXPECT_TRUE(e.contains("uncompressedSize"));
        EXPECT_TRUE(e.contains("compressedSize"));
        EXPECT_TRUE(e.contains("encrypted"));
        EXPECT_TRUE(e.contains("modified"));
        if (e["path"].get<std::string>() == "empty" && e["isDirectory"].get<bool>()) {
            foundDir = true;
        }
    }
    EXPECT_TRUE(foundDir);

    std::filesystem::remove_all(dir, ec);
}

TEST(QiankunPreviewTest, OfficeDocxPptxXlsxEpubRtfAndLegacy) {
    using tools3000::core::getQiankunPreview;
    using namespace qiankun_preview_test;

    std::error_code ec;
    const auto dir = std::filesystem::temp_directory_path() /
        (L"Tools3000_QiankunPreview_Office_" + std::to_wstring(GetCurrentProcessId()));
    std::filesystem::remove_all(dir, ec);
    std::filesystem::create_directories(dir, ec);

    // DOCX
    const auto docxPath = dir / L"guide.docx";
    writeMinimalDeflatedZip(docxPath, {
        {"word/document.xml",
         R"(<?xml version="1.0" encoding="UTF-8"?><w:document><w:body><w:p><w:r><w:t>云南</w:t><w:t>攻略</w:t></w:r></w:p><w:tbl><w:tr><w:tc><w:p><w:r><w:t>天数</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>景点</w:t></w:r></w:p></w:tc></w:tr></w:tbl></w:body></w:document>)"},
    });
    auto r = getQiankunPreview(toUtf8Path(docxPath));
    ASSERT_TRUE(r.value("success", false)) << r.value("error", "");
    EXPECT_EQ(r.value("kind", ""), "office");
    EXPECT_EQ(r["office"]["format"].get<std::string>(), "docx");
    EXPECT_NE(r.value("text", "").find("云南攻略"), std::string::npos);
    EXPECT_NE(r.value("text", "").find("景点"), std::string::npos);
    EXPECT_GE(r["office"]["paragraphCount"].get<int>(), 2);

    // PPTX
    const auto pptxPath = dir / L"deck.pptx";
    writeMinimalDeflatedZip(pptxPath, {
        {"ppt/slides/slide1.xml",
         R"(<p:sld><p:cSld><p:spTree><p:sp><p:txBody><a:p><a:r><a:t>第一页</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>)"},
        {"ppt/slides/slide2.xml",
         R"(<p:sld><p:cSld><p:spTree><p:sp><p:txBody><a:p><a:r><a:t>第二页</a:t></a:r></a:p></p:txBody></p:sp></p:spTree></p:cSld></p:sld>)"},
    });
    r = getQiankunPreview(toUtf8Path(pptxPath));
    ASSERT_TRUE(r.value("success", false)) << r.value("error", "");
    EXPECT_EQ(r["office"]["format"].get<std::string>(), "pptx");
    EXPECT_EQ(r["office"]["slideCount"].get<int>(), 2);
    EXPECT_NE(r.value("text", "").find("第一页"), std::string::npos);
    EXPECT_NE(r.value("text", "").find("第二页"), std::string::npos);

    // XLSX
    const auto xlsxPath = dir / L"budget.xlsx";
    writeMinimalDeflatedZip(xlsxPath, {
        {"xl/workbook.xml",
         R"(<?xml version="1.0" encoding="UTF-8"?><workbook><sheets><sheet name="行程预算" sheetId="1" r:id="rId1"/></sheets></workbook>)"},
        {"xl/_rels/workbook.xml.rels",
         R"(<?xml version="1.0" encoding="UTF-8"?><Relationships><Relationship Id="rId1" Target="worksheets/sheet1.xml"/></Relationships>)"},
        {"xl/sharedStrings.xml",
         R"(<?xml version="1.0" encoding="UTF-8"?><sst><si><t>项目</t></si><si><t>预算</t></si><si><t>民宿</t></si></sst>)"},
        {"xl/worksheets/sheet1.xml",
         R"(<?xml version="1.0" encoding="UTF-8"?><worksheet><sheetData><row r="1"><c r="A1" t="s"><v>0</v></c><c r="B1" t="s"><v>1</v></c></row><row r="2"><c r="A2" t="s"><v>2</v></c><c r="B2"><v>1280</v></c></row></sheetData></worksheet>)"},
    });
    r = getQiankunPreview(toUtf8Path(xlsxPath));
    ASSERT_TRUE(r.value("success", false)) << r.value("error", "");
    EXPECT_EQ(r.value("kind", ""), "office");
    ASSERT_TRUE(r["table"].is_object());
    EXPECT_EQ(r["table"]["sheetName"].get<std::string>(), "行程预算");
    ASSERT_EQ(r["table"]["headers"].size(), 2u);
    EXPECT_EQ(r["table"]["headers"][0].get<std::string>(), "项目");
    EXPECT_EQ(r["table"]["headers"][1].get<std::string>(), "预算");
    ASSERT_EQ(r["table"]["rows"].size(), 1u);
    EXPECT_EQ(r["table"]["rows"][0][0].get<std::string>(), "民宿");
    EXPECT_EQ(r["table"]["rows"][0][1].get<std::string>(), "1280");
    EXPECT_EQ(r["table"]["totalRows"].get<int>(), 1);
    EXPECT_FALSE(r["table"]["truncated"].get<bool>());
    ASSERT_EQ(r["office"]["sheetNames"].size(), 1u);
    EXPECT_EQ(r["office"]["sheetNames"][0].get<std::string>(), "行程预算");

    // EPUB
    const auto epubPath = dir / L"book.epub";
    writeMinimalDeflatedZip(epubPath, {
        {"META-INF/container.xml",
         R"(<?xml version="1.0"?><container><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>)"},
        {"OEBPS/content.opf",
         R"(<?xml version="1.0"?><package><manifest><item id="ch1" href="chapter1.xhtml" media-type="application/xhtml+xml"/></manifest><spine><itemref idref="ch1"/></spine></package>)"},
        {"OEBPS/chapter1.xhtml",
         R"(<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>Hidden</title><style>p{color:red}</style></head><body><h1>第一章</h1><p>Hello &amp; EPUB</p><script>var x=1;</script></body></html>)"},
    });
    r = getQiankunPreview(toUtf8Path(epubPath));
    ASSERT_TRUE(r.value("success", false)) << r.value("error", "");
    EXPECT_EQ(r.value("kind", ""), "office");
    EXPECT_EQ(r["office"]["format"].get<std::string>(), "epub");
    const std::string epubText = r.value("text", "");
    EXPECT_NE(epubText.find("第一章"), std::string::npos);
    EXPECT_NE(epubText.find("Hello & EPUB"), std::string::npos);
    EXPECT_EQ(epubText.find("Hidden"), std::string::npos);
    EXPECT_EQ(epubText.find("var x"), std::string::npos);

    // RTF 去控制字 + \uN Unicode
    const auto rtfPath = dir / L"note.rtf";
    writeText(rtfPath,
        R"({\rtf1\ansi{\fonttbl{\f0 Arial;}}\f0 Hello \b World\b0\par Second \u20013?\u25991?})");
    r = getQiankunPreview(toUtf8Path(rtfPath));
    ASSERT_TRUE(r.value("success", false)) << r.value("error", "");
    EXPECT_EQ(r.value("kind", ""), "office");
    EXPECT_EQ(r["office"]["format"].get<std::string>(), "rtf");
    EXPECT_NE(r.value("text", "").find("Hello World"), std::string::npos);
    EXPECT_NE(r.value("text", "").find("中文"), std::string::npos);

    // 旧版 .doc 无效文件：明确失败且不崩溃
    const auto badDocPath = dir / L"legacy.doc";
    writeText(badDocPath, "this is not a compound document");
    r = getQiankunPreview(toUtf8Path(badDocPath));
    EXPECT_FALSE(r.value("success", true));
    EXPECT_FALSE(r.value("error", "").empty());
    EXPECT_EQ(r.value("kind", ""), "office");

    // 损坏 DOCX
    const auto badDocxPath = dir / L"broken.docx";
    writeText(badDocxPath, "PK\x03\x04broken");
    r = getQiankunPreview(toUtf8Path(badDocxPath));
    EXPECT_FALSE(r.value("success", true));
    EXPECT_FALSE(r.value("error", "").empty());

    std::filesystem::remove_all(dir, ec);
}

TEST(QiankunPreviewTest, OfficeRendererReusesInstalledSuiteWhenAvailable) {
    using tools3000::core::getQiankunPreview;
    using namespace qiankun_preview_test;

    std::error_code ec;
    const auto dir = std::filesystem::temp_directory_path() /
        (L"Tools3000_QiankunPreview_LocalOffice_" + std::to_wstring(GetCurrentProcessId()));
    std::filesystem::remove_all(dir, ec);
    std::filesystem::create_directories(dir, ec);

    // 结构完整的 DOCX：LibreOffice / GenOffice 可据此生成真实分页 PDF。
    const auto docxPath = dir / L"render-me.docx";
    writeMinimalDeflatedZip(docxPath, {
        {"[Content_Types].xml",
         R"(<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>)"},
        {"_rels/.rels",
         R"(<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>)"},
        {"word/document.xml",
         R"(<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>乾坤文档预览测试</w:t></w:r></w:p><w:p><w:r><w:t>复用本机 Office 渲染为分页 PDF。</w:t></w:r></w:p></w:body></w:document>)"},
    });

    auto r = getQiankunPreview(toUtf8Path(docxPath), 0);
    ASSERT_TRUE(r.value("success", false)) << r.value("error", "");
    EXPECT_EQ(r.value("kind", ""), "office");
    const std::string renderer = r["office"].value("renderer", "");
    if (renderer.empty()) {
        GTEST_SKIP() << "no supported local Office renderer (LibreOffice/GenOffice) is installed";
    }
    EXPECT_TRUE(renderer == "LibreOffice" || renderer == "GenOffice") << renderer;
    ASSERT_TRUE(r["pdf"].is_object());
    EXPECT_TRUE(r["pdf"].value("rendered", false));
    EXPECT_GE(r["pdf"].value("pageCount", 0), 1);
    EXPECT_EQ(r["pdf"].value("page", -1), 0);
    EXPECT_GT(r["pdf"].value("width", 0), 0);
    EXPECT_GT(r["pdf"].value("height", 0), 0);

    const std::string imagePath = r["pdf"].value("imagePath", "");
    ASSERT_FALSE(imagePath.empty());
    const auto cachedPng = std::filesystem::path(WinUtils::utf8ToWstring(imagePath));
    ASSERT_TRUE(std::filesystem::exists(cachedPng));
    {
        std::ifstream f(cachedPng, std::ios::binary);
        uint8_t sig[8]{};
        f.read(reinterpret_cast<char*>(sig), 8);
        EXPECT_EQ(std::memcmp(sig, "\x89PNG\r\n\x1a\n", 8), 0);
    }

    // 页码越界夹紧到最后一页，重复请求命中同一 PNG 缓存。
    const auto clamped = getQiankunPreview(toUtf8Path(docxPath), 99);
    ASSERT_TRUE(clamped.value("success", false));
    EXPECT_EQ(clamped["pdf"].value("page", -1),
              clamped["pdf"].value("pageCount", 0) - 1);
    const auto repeated = getQiankunPreview(toUtf8Path(docxPath), 0);
    ASSERT_TRUE(repeated.value("success", false));
    EXPECT_EQ(repeated["pdf"].value("imagePath", ""), imagePath);

    // 若本机装有 GenOffice，强制走 GenOffice 后备路径并验证同样能产出分页 PDF。
    wchar_t localAppData[MAX_PATH]{};
    const DWORD localLen = GetEnvironmentVariableW(L"LOCALAPPDATA", localAppData, MAX_PATH);
    const std::filesystem::path genExe = localLen > 0
        ? std::filesystem::path(localAppData) / L"Programs" / L"GenOffice" / L"GenOffice.exe"
        : std::filesystem::path{};
    if (!genExe.empty() && std::filesystem::exists(genExe)) {
        _putenv_s("TOOLS3000_PREVIEW_OFFICE_ENGINE", "genoffice");
        const auto genResult = getQiankunPreview(toUtf8Path(docxPath), 0);
        _putenv_s("TOOLS3000_PREVIEW_OFFICE_ENGINE", "");
        ASSERT_TRUE(genResult.value("success", false)) << genResult.value("error", "");
        EXPECT_EQ(genResult["office"].value("renderer", ""), "GenOffice");
        EXPECT_TRUE(genResult["pdf"].value("rendered", false));
    }

    // 结构完整的 XLSX 保留更易读的表格视图，不强行换成缩小的页面图。
    const auto xlsxPath = dir / L"render-sheet.xlsx";
    writeMinimalDeflatedZip(xlsxPath, {
        {"[Content_Types].xml",
         R"(<?xml version="1.0" encoding="UTF-8"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/></Types>)"},
        {"_rels/.rels",
         R"(<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>)"},
        {"xl/workbook.xml",
         R"(<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="乾坤表格" sheetId="1" r:id="rId1"/></sheets></workbook>)"},
        {"xl/worksheets/sheet1.xml",
         R"(<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>名称</t></is></c><c r="B1" t="inlineStr"><is><t>数值</t></is></c></row><row r="2"><c r="A2" t="inlineStr"><is><t>乾坤引擎</t></is></c><c r="B2"><v>42</v></c></row></sheetData></worksheet>)"},
    });
    const auto sheet = getQiankunPreview(toUtf8Path(xlsxPath), 0);
    ASSERT_TRUE(sheet.value("success", false)) << sheet.value("error", "");
    EXPECT_TRUE(sheet["table"].is_object());
    EXPECT_FALSE(sheet["pdf"].is_object());

    // RTF 没有表格解析器，走本机 Office 渲染为分页 PDF。
    const auto rtfPath = dir / L"render-me.rtf";
    writeText(rtfPath,
              "{\\rtf1\\ansi\\deff0 {\\fonttbl {\\f0 Arial;}}\\f0\\fs28 "
              "乾坤 Office 预览\\par 第二行}");
    const auto rtf = getQiankunPreview(toUtf8Path(rtfPath), 0);
    ASSERT_TRUE(rtf.value("success", false)) << rtf.value("error", "");
    EXPECT_FALSE(rtf["office"].value("renderer", "").empty());
    EXPECT_TRUE(rtf["pdf"].value("rendered", false));

    std::filesystem::remove_all(dir, ec);
}

TEST(QiankunPreviewTest, PdfRendersToCacheAndHandlesInvalid) {
    using tools3000::core::getQiankunPreview;
    using namespace qiankun_preview_test;

    std::error_code ec;
    const auto dir = std::filesystem::temp_directory_path() /
        (L"Tools3000_QiankunPreview_Pdf_" + std::to_wstring(GetCurrentProcessId()));
    std::filesystem::remove_all(dir, ec);
    std::filesystem::create_directories(dir, ec);

    const auto pdfPath = dir / L"two-pages.pdf";
    writeMinimalTwoPagePdf(pdfPath);

    auto r = getQiankunPreview(toUtf8Path(pdfPath), 1);
    ASSERT_TRUE(r.value("success", false)) << r.value("error", "");
    EXPECT_EQ(r.value("kind", ""), "pdf");
    ASSERT_TRUE(r["pdf"].is_object());
    EXPECT_EQ(r["pdf"]["pageCount"].get<int>(), 2);
    EXPECT_EQ(r["pdf"]["page"].get<int>(), 1);
    EXPECT_TRUE(r["pdf"]["rendered"].get<bool>());
    EXPECT_GT(r["pdf"]["width"].get<int>(), 0);
    EXPECT_GT(r["pdf"]["height"].get<int>(), 0);

    const std::string imagePath = r["pdf"]["imagePath"].get<std::string>();
    ASSERT_FALSE(imagePath.empty());
    EXPECT_NE(imagePath.find("preview-cache"), std::string::npos);
    const auto cachedPng = std::filesystem::path(WinUtils::utf8ToWstring(imagePath));
    ASSERT_TRUE(std::filesystem::exists(cachedPng));
    {
        std::ifstream f(cachedPng, std::ios::binary);
        uint8_t sig[8]{};
        f.read(reinterpret_cast<char*>(sig), 8);
        EXPECT_EQ(std::memcmp(sig, "\x89PNG\r\n\x1a\n", 8), 0);
    }

    // 同一页重复请求命中同一缓存文件
    const auto rRepeat = getQiankunPreview(toUtf8Path(pdfPath), 1);
    ASSERT_TRUE(rRepeat.value("success", false));
    EXPECT_EQ(rRepeat["pdf"]["imagePath"].get<std::string>(), imagePath);

    // 越界页码自动夹紧到最后一页
    const auto rClamp = getQiankunPreview(toUtf8Path(pdfPath), 99);
    ASSERT_TRUE(rClamp.value("success", false));
    EXPECT_EQ(rClamp["pdf"]["page"].get<int>(), 1);
    EXPECT_TRUE(rClamp["pdf"]["rendered"].get<bool>());

    // 零锁：预览后立即删除原 PDF 必须成功
    std::error_code delEc;
    EXPECT_TRUE(std::filesystem::remove(pdfPath, delEc));

    // 无效 PDF：返回可读错误，不崩溃
    const auto badPdf = dir / L"bad.pdf";
    writeText(badPdf, "%PDF-1.4\nnot really a pdf\n");
    const auto rb = getQiankunPreview(toUtf8Path(badPdf));
    EXPECT_FALSE(rb.value("success", true));
    EXPECT_FALSE(rb.value("error", "").empty());
    EXPECT_EQ(rb.value("kind", ""), "pdf");
    ASSERT_TRUE(rb["pdf"].is_object());
    EXPECT_FALSE(rb["pdf"]["rendered"].get<bool>());

    std::filesystem::remove_all(dir, ec);
}

TEST(QiankunPreviewTest, MediaAudioAndVideoGraceful) {
    using tools3000::core::getQiankunPreview;
    using namespace qiankun_preview_test;

    std::error_code ec;
    const auto dir = std::filesystem::temp_directory_path() /
        (L"Tools3000_QiankunPreview_Media_" + std::to_wstring(GetCurrentProcessId()));
    std::filesystem::remove_all(dir, ec);
    std::filesystem::create_directories(dir, ec);

    // 最小 8kHz 8-bit 单声道 WAV
    const uint32_t dataSize = 8000;
    std::vector<uint8_t> wav;
    auto pushLe16 = [&](uint16_t v) {
        wav.push_back(static_cast<uint8_t>(v & 0xFFu));
        wav.push_back(static_cast<uint8_t>((v >> 8) & 0xFFu));
    };
    auto pushLe32 = [&](uint32_t v) {
        wav.push_back(static_cast<uint8_t>(v & 0xFFu));
        wav.push_back(static_cast<uint8_t>((v >> 8) & 0xFFu));
        wav.push_back(static_cast<uint8_t>((v >> 16) & 0xFFu));
        wav.push_back(static_cast<uint8_t>((v >> 24) & 0xFFu));
    };
    wav.insert(wav.end(), {'R', 'I', 'F', 'F'});
    pushLe32(36u + dataSize);
    wav.insert(wav.end(), {'W', 'A', 'V', 'E', 'f', 'm', 't', ' '});
    pushLe32(16u);
    pushLe16(1u);
    pushLe16(1u);
    pushLe32(8000u);
    pushLe32(8000u);
    pushLe16(1u);
    pushLe16(8u);
    wav.insert(wav.end(), {'d', 'a', 't', 'a'});
    pushLe32(dataSize);
    wav.resize(wav.size() + dataSize, 128);

    const auto wavPath = dir / L"tone.wav";
    writeBytes(wavPath, wav);

    auto r = getQiankunPreview(toUtf8Path(wavPath));
    ASSERT_TRUE(r.value("success", false)) << r.value("error", "");
    EXPECT_EQ(r.value("kind", ""), "audio");
    ASSERT_TRUE(r["media"].is_object());
    EXPECT_TRUE(r["media"]["hasAudio"].get<bool>());
    EXPECT_FALSE(r["media"]["hasVideo"].get<bool>());
    EXPECT_TRUE(r["media"]["framePaths"].is_array());
    EXPECT_TRUE(r["media"]["framePaths"].empty());

    // 伪视频：不得崩溃，返回 media 结构与 hasVideo=true
    const auto mp4Path = dir / L"dummy.mp4";
    writeText(mp4Path, "not a real mp4");
    r = getQiankunPreview(toUtf8Path(mp4Path));
    EXPECT_EQ(r.value("kind", ""), "video");
    ASSERT_TRUE(r["media"].is_object());
    EXPECT_TRUE(r["media"]["hasVideo"].get<bool>());
    EXPECT_TRUE(r["media"]["framePaths"].is_array());

    std::filesystem::remove_all(dir, ec);
}
