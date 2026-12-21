#pragma once
// 本机功能使用次数。只写在用户数据目录，不上传、不弹窗。
// 过一段时间看 feature-use.json：count 一直是 0 的，就是可以砍的功能。

#ifndef TOOLS3000_CORE_STATS_FEATUREUSAGE_H
#define TOOLS3000_CORE_STATS_FEATUREUSAGE_H

#include "core/utils/Export.h"

#include <string_view>

namespace tools3000::core {

class TOOLS3000CORE_API FeatureUsage {
public:
    static void note(std::string_view id);
    static void flush(bool force);
};

}  // namespace tools3000::core

#endif
