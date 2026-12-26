#pragma once
// ─────────────────────────────────────────────────────────────────────────────
// QiankunPreview.h — Qiankun (Tools3000) 统一内置预览引擎 (Tools3000Core)
//
// 为 GPUI 宿主 `preview.get` 提供单一入口：文本/代码/Markdown、图片、PDF、
// 压缩包、音视频元数据与缩略图、Office 文档/表格/EPUB/RTF/CSV/TSV。
// 所有预览结果均以固定 JSON 结构返回，不执行外部程序，不修改用户文件。
// ─────────────────────────────────────────────────────────────────────────────

#ifndef TOOLS3000_CORE_UTILS_QIANKUNPREVIEW_H
#define TOOLS3000_CORE_UTILS_QIANKUNPREVIEW_H

#include "core/utils/Export.h"

#include <nlohmann/json.hpp>

#include <string>

namespace tools3000::core {

/// 获取指定文件的统一预览数据。
///
/// 返回 JSON 字段固定为：
///   success, error, kind, title, path, mime, size, text, markdown, toc,
///   image, pdf, archive, media, table, office
/// toc 条目中的 line 为 1-based 行号；image/pdf/archive/media/table/office 无数据时为 null。
///
/// @param pathUtf8  文件路径 (UTF-8)
/// @param page      PDF 页码 (0-based，越界时自动夹紧到有效范围)
/// @param maxChars  文本类内容的最大字符数上限 (UTF-8 码点)
TOOLS3000CORE_API nlohmann::json getQiankunPreview(const std::string& pathUtf8,
                                                   int page = 0,
                                                   int maxChars = 200000);

}  // namespace tools3000::core

#endif  // TOOLS3000_CORE_UTILS_QIANKUNPREVIEW_H
