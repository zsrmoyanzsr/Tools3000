// ─────────────────────────────────────────────────────────────────────────────
// SystemCommandCatalog.cpp — 进程内超轻量 Windows 极客系统命令目录与白名单执行器
// ─────────────────────────────────────────────────────────────────────────────

#include "search/SystemCommandCatalog.h"
#include "search/SearchTextMatcher.h"

#include <windows.h>
#include <shellapi.h>

#include <algorithm>
#include <array>
#include <cctype>
#include <chrono>
#include <mutex>
#include <thread>

namespace tools3000::search {

namespace {

constexpr std::array<SystemCommandSpec, 176> kBuiltinCommands = {{
    {
        "env",
        "search.cmd.env",
        "Edit System Environment Variables",
        "编辑系统环境变量",
        "rundll32.exe sysdm.cpl,EditEnvironmentVariables",
        "env environment variables path sysdm huanjing huanjingbianliang hjbl 环境变量 编辑环境变量 系统环境变量 路径",
        L"rundll32.exe",
        L"sysdm.cpl,EditEnvironmentVariables",
        nullptr,
        "sliders",
        true,
        false,
    },
    {
        "services",
        "search.cmd.services",
        "Windows Services",
        "Windows 服务管理",
        "services.msc",
        "services services.msc svc fuwu fw 服务 服务管理 系统服务",
        L"services.msc",
        nullptr,
        nullptr,
        "settings",
        true,
        false,
    },
    {
        "devmgmt",
        "search.cmd.devmgmt",
        "Device Manager",
        "设备管理器",
        "devmgmt.msc",
        "devmgmt devmgmt.msc device manager driver shebei sbglq 设备管理器 设备 驱动",
        L"devmgmt.msc",
        nullptr,
        nullptr,
        "cpu",
        true,
        false,
    },
    {
        "ncpa",
        "search.cmd.ncpa",
        "Network Connections",
        "网络连接与适配器",
        "ncpa.cpl",
        "ncpa ncpa.cpl network adapter ethernet wifi wangluo wllj 网络连接 网卡 适配器",
        L"ncpa.cpl",
        nullptr,
        nullptr,
        "network",
        true,
        false,
    },
    {
        "regedit",
        "search.cmd.regedit",
        "Registry Editor",
        "注册表编辑器",
        "regedit.exe",
        "regedit registry editor reg zhucebiao zcb 注册表 注册表编辑器",
        L"regedit.exe",
        nullptr,
        nullptr,
        "wrench",
        true,
        false,
    },
    {
        "cmd",
        "search.cmd.cmd",
        "Command Prompt",
        "命令提示符",
        "cmd.exe",
        "cmd command prompt console mingling mltsf 命令提示符 命令行",
        L"cmd.exe",
        nullptr,
        nullptr,
        "terminal",
        true,
        false,
    },
    {
        "wt",
        "search.cmd.wt",
        "Windows Terminal",
        "Windows 终端",
        "wt.exe",
        "wt terminal windows terminal shell zhongduan zd 终端",
        L"wt.exe",
        nullptr,
        L"powershell.exe",
        "terminal",
        true,
        false,
    },
    {
        "powershell",
        "search.cmd.powershell",
        "Windows PowerShell",
        "Windows PowerShell",
        "powershell.exe",
        "powershell pwsh ps shell 命令行 终端",
        L"powershell.exe",
        nullptr,
        nullptr,
        "terminal",
        true,
        false,
    },
    {
        "taskmgr",
        "search.cmd.taskmgr",
        "Task Manager",
        "任务管理器",
        "taskmgr.exe",
        "taskmgr task manager process renwu rwglq 任务管理器 进程 性能",
        L"taskmgr.exe",
        nullptr,
        nullptr,
        "activity",
        true,
        false,
    },
    {
        "resmon",
        "search.cmd.resmon",
        "Resource Monitor",
        "资源监视器",
        "resmon.exe",
        "resmon resource monitor ziyuan zyjsq 资源监视器 句柄 端口",
        L"resmon.exe",
        nullptr,
        nullptr,
        "activity",
        true,
        false,
    },
    {
        "perfmon",
        "search.cmd.perfmon",
        "Performance Monitor",
        "性能监视器",
        "perfmon.exe",
        "perfmon performance monitor xingneng xnjsq 性能监视器",
        L"perfmon.exe",
        nullptr,
        nullptr,
        "activity",
        true,
        false,
    },
    {
        "diskmgmt",
        "search.cmd.diskmgmt",
        "Disk Management",
        "磁盘管理",
        "diskmgmt.msc",
        "diskmgmt disk management partition volume cipan cpgl 磁盘管理 分区 卷",
        L"diskmgmt.msc",
        nullptr,
        nullptr,
        "harddrive",
        true,
        false,
    },
    {
        "compmgmt",
        "search.cmd.compmgmt",
        "Computer Management",
        "计算机管理",
        "compmgmt.msc",
        "compmgmt computer management jisuanji jsjgl 计算机管理",
        L"compmgmt.msc",
        nullptr,
        nullptr,
        "settings",
        true,
        false,
    },
    {
        "eventvwr",
        "search.cmd.eventvwr",
        "Event Viewer",
        "事件查看器",
        "eventvwr.msc",
        "eventvwr event viewer logs shijian sjckq 事件查看器 系统日志",
        L"eventvwr.msc",
        nullptr,
        nullptr,
        "filetext",
        true,
        false,
    },
    {
        "gpedit",
        "search.cmd.gpedit",
        "Local Group Policy Editor",
        "本地组策略编辑器",
        "gpedit.msc",
        "gpedit group policy zucelue zcl 组策略 本地组策略",
        L"gpedit.msc",
        nullptr,
        nullptr,
        "shield",
        true,
        false,
    },
    {
        "secpol",
        "search.cmd.secpol",
        "Local Security Policy",
        "本地安全策略",
        "secpol.msc",
        "secpol security policy anquan aqcl 安全策略 本地安全策略",
        L"secpol.msc",
        nullptr,
        nullptr,
        "shield",
        true,
        false,
    },
    {
        "mstsc",
        "search.cmd.mstsc",
        "Remote Desktop Connection",
        "远程桌面连接",
        "mstsc.exe",
        "mstsc rdp remote desktop yuancheng yczm 远程桌面",
        L"mstsc.exe",
        nullptr,
        nullptr,
        "monitor",
        true,
        false,
    },
    {
        "control",
        "search.cmd.control",
        "Control Panel",
        "控制面板",
        "control.exe",
        "control control panel kongzhi kzmb 控制面板",
        L"control.exe",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "appwiz",
        "search.cmd.appwiz",
        "Programs and Features",
        "程序和功能（卸载软件）",
        "appwiz.cpl",
        "appwiz appwiz.cpl programs features uninstall chengxu xiezai cxhgn 程序和功能 卸载软件",
        L"appwiz.cpl",
        nullptr,
        nullptr,
        "wrench",
        false,
        false,
    },
    {
        "inetcpl",
        "search.cmd.inetcpl",
        "Internet Options & Proxy",
        "Internet 属性与代理",
        "inetcpl.cpl",
        "inetcpl inetcpl.cpl internet options proxy daili wangluoshuxing 代理 互联网选项",
        L"inetcpl.cpl",
        nullptr,
        nullptr,
        "network",
        false,
        false,
    },
    {
        "firewall",
        "search.cmd.firewall",
        "Windows Defender Firewall",
        "Windows 防火墙高级安全",
        "wf.msc",
        "firewall wf.msc defender fanghuoqiang fhq 防火墙 端口规则",
        L"wf.msc",
        nullptr,
        nullptr,
        "shield",
        true,
        false,
    },
    {
        "sysdm",
        "search.cmd.sysdm",
        "System Properties",
        "系统属性",
        "sysdm.cpl",
        "sysdm sysdm.cpl system properties computer name xitongshuxing xtsx 系统属性 高级系统设置",
        L"sysdm.cpl",
        nullptr,
        nullptr,
        "settings",
        true,
        false,
    },
    {
        "msinfo32",
        "search.cmd.msinfo32",
        "System Information",
        "系统信息",
        "msinfo32.exe",
        "msinfo32 system information hardware bios xitongxinxi xtxx 系统信息 硬件信息",
        L"msinfo32.exe",
        nullptr,
        nullptr,
        "cpu",
        false,
        false,
    },
    {
        "dxdiag",
        "search.cmd.dxdiag",
        "DirectX Diagnostic Tool",
        "DirectX 诊断工具",
        "dxdiag.exe",
        "dxdiag directx diagnostic gpu xianka zhenduan 诊断工具 显卡信息",
        L"dxdiag.exe",
        nullptr,
        nullptr,
        "cpu",
        false,
        false,
    },
    {
        "winver",
        "search.cmd.winver",
        "About Windows Version",
        "关于 Windows 版本",
        "winver.exe",
        "winver windows version build banben xtbb 系统版本 关于Windows",
        L"winver.exe",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "netplwiz",
        "search.cmd.netplwiz",
        "User Accounts",
        "用户账户管理",
        "netplwiz.exe",
        "netplwiz user accounts login yonghu yhzh 用户账户 自动登录",
        L"netplwiz.exe",
        nullptr,
        nullptr,
        "shield",
        true,
        false,
    },
    {
        "taskschd",
        "search.cmd.taskschd",
        "Task Scheduler",
        "任务计划程序",
        "taskschd.msc",
        "taskschd task scheduler cron jihua rwjh 任务计划程序 定时任务",
        L"taskschd.msc",
        nullptr,
        nullptr,
        "settings",
        true,
        false,
    },
    {
        "certmgr",
        "search.cmd.certmgr",
        "Certificate Manager",
        "证书管理器",
        "certmgr.msc",
        "certmgr certificates ssl tls zhengshu zsgl 证书管理 证书管理器",
        L"certmgr.msc",
        nullptr,
        nullptr,
        "shield",
        true,
        false,
    },
    {
        "cleanmgr",
        "search.cmd.cleanmgr",
        "Disk Cleanup",
        "磁盘清理",
        "cleanmgr.exe",
        "cleanmgr disk cleanup qingli cpql 磁盘清理 垃圾清理",
        L"cleanmgr.exe",
        nullptr,
        nullptr,
        "harddrive",
        true,
        false,
    },
    {
        "calc",
        "search.cmd.calc",
        "Calculator",
        "计算器",
        "calc.exe",
        "calc calculator jisuanqi jsq 计算器",
        L"calc.exe",
        nullptr,
        nullptr,
        "wrench",
        false,
        false,
    },
    {
        "notepad",
        "search.cmd.notepad",
        "Notepad",
        "记事本",
        "notepad.exe",
        "notepad editor jishiben jsb 记事本",
        L"notepad.exe",
        nullptr,
        nullptr,
        "filetext",
        true,
        false,
    },
    {
        "charmap",
        "search.cmd.charmap",
        "Character Map",
        "字符映射表",
        "charmap.exe",
        "charmap character map unicode zifu zfysb 字符映射表",
        L"charmap.exe",
        nullptr,
        nullptr,
        "filetext",
        false,
        false,
    },
    {
        "hosts",
        "search.cmd.hosts",
        "Edit Windows Hosts File",
        "编辑 Hosts 文件",
        "notepad.exe %SystemRoot%\\System32\\drivers\\etc\\hosts",
        "hosts etc dns yuming 域名映射 hosts文件",
        L"notepad.exe",
        nullptr,
        nullptr,
        "filetext",
        true,
        true,
    },
    {
        "startup",
        "search.cmd.startup",
        "Startup Apps Settings",
        "开机启动应用设置",
        "ms-settings:startupapps",
        "startup startupapps autostart kaiji qidong kjx 开机启动 启动项",
        L"ms-settings:startupapps",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "windowsupdate",
        "search.cmd.windowsupdate",
        "Windows Update",
        "Windows 系统更新",
        "ms-settings:windowsupdate",
        "windowsupdate update wu gengxin xtgx 系统更新 Windows更新",
        L"ms-settings:windowsupdate",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "display",
        "search.cmd.display",
        "Display & DPI Settings",
        "显示与缩放设置",
        "ms-settings:display",
        "display monitor screen resolution dpi scale xianshi xssz 显示设置 分辨率 缩放",
        L"ms-settings:display",
        nullptr,
        nullptr,
        "monitor",
        false,
        false,
    },
    {
        "sound",
        "search.cmd.sound",
        "Sound Devices Settings",
        "声音设备设置",
        "mmsys.cpl",
        "sound audio mmsys speaker mic shengyin yinpin sysz 声音 音频设置",
        L"mmsys.cpl",
        nullptr,
        nullptr,
        "sliders",
        false,
        false,
    },
    {
        "displayadvanced",
        "search.cmd.displayadvanced",
        "Advanced Display Settings",
        "高级显示设置",
        "ms-settings:display-advanced",
        "displayadvanced advanced display refresh rate gaoji xianshi gjxs 高级显示 高级显示设置 刷新率",
        L"ms-settings:display-advanced",
        nullptr,
        nullptr,
        "monitor",
        false,
        false,
    },
    {
        "nightlight",
        "search.cmd.nightlight",
        "Night Light",
        "夜间模式",
        "ms-settings:nightlight",
        "nightlight night light blue light filter yejian moshi yjms 夜间模式 护眼模式 夜灯",
        L"ms-settings:nightlight",
        nullptr,
        nullptr,
        "monitor",
        false,
        false,
    },
    {
        "graphics",
        "search.cmd.graphics",
        "Graphics Settings",
        "图形设置",
        "ms-settings:display-advancedgraphics",
        "graphics gpu graphics settings tuxing txsz 图形 图形设置 显卡设置",
        L"ms-settings:display-advancedgraphics",
        nullptr,
        nullptr,
        "cpu",
        false,
        false,
    },
    {
        "soundsettings",
        "search.cmd.soundsettings",
        "Sound Settings",
        "声音设置",
        "ms-settings:sound",
        "soundsettings sound settings audio shengyin sysz 声音 声音设置 音量设置",
        L"ms-settings:sound",
        nullptr,
        nullptr,
        "sliders",
        false,
        false,
    },
    {
        "sounddevices",
        "search.cmd.sounddevices",
        "Manage Sound Devices",
        "管理声音设备",
        "ms-settings:sound-devices",
        "sounddevices sound devices manage audio input output guanli shengyin sb glsb 管理声音设备 输入设备 输出设备",
        L"ms-settings:sound-devices",
        nullptr,
        nullptr,
        "sliders",
        false,
        false,
    },
    {
        "appvolume",
        "search.cmd.appvolume",
        "App Volume & Device Preferences",
        "应用音量和设备首选项",
        "ms-settings:apps-volume",
        "appvolume app-volume volume-mixer per-app yingyongyinliang yyyy 应用音量 音量合成器 应用音量设置",
        L"ms-settings:apps-volume",
        nullptr,
        nullptr,
        "sliders",
        false,
        false,
    },
    {
        "notifications",
        "search.cmd.notifications",
        "Notifications & Actions",
        "通知和操作",
        "ms-settings:notifications",
        "notifications notification actions alerts tongzhi tz 通知 通知设置 通知中心",
        L"ms-settings:notifications",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "focus",
        "search.cmd.focus",
        "Focus",
        "专注",
        "ms-settings:focus",
        "focus focusassist concentration zhuanzhu zz 专注 专注助手 免打扰",
        L"ms-settings:focus",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "quiethours",
        "search.cmd.quiethours",
        "Focus Assist (Automatic Rules)",
        "专注助手（自动规则）",
        "ms-settings:quiethours",
        "quiethours quiet hours focus assist automatic rules zidong guize zdgz 自动规则 专注助手 安静时间",
        L"ms-settings:quiethours",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "powersleep",
        "search.cmd.powersleep",
        "Power & Sleep Settings",
        "电源和睡眠设置",
        "ms-settings:powersleep",
        "powersleep power sleep timeout screen dianyuan dy sm 电源 睡眠 电源和睡眠 息屏",
        L"ms-settings:powersleep",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "batterysaver",
        "search.cmd.batterysaver",
        "Battery Saver",
        "节电模式",
        "ms-settings:batterysaver",
        "batterysaver battery saver dianchi dc jdms 电池 节电模式 省电",
        L"ms-settings:batterysaver",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "batterysettings",
        "search.cmd.batterysettings",
        "Battery Saver Settings",
        "电池节电设置",
        "ms-settings:batterysaver-settings",
        "batterysettings battery settings dianchi shezhi dcs 电池设置 节电设置 电池电量",
        L"ms-settings:batterysaver-settings",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "batteryusage",
        "search.cmd.batteryusage",
        "Battery Usage by App",
        "电池使用情况",
        "ms-settings:batterysaver-usagedetails",
        "batteryusage battery usage per app dianchi shiyong dcsy 电池使用情况 耗电 电量",
        L"ms-settings:batterysaver-usagedetails",
        nullptr,
        nullptr,
        "activity",
        false,
        false,
    },
    {
        "storage",
        "search.cmd.storage",
        "Storage Settings",
        "存储设置",
        "ms-settings:storagesense",
        "storage disk space cunchu cc 存储 存储空间 磁盘空间",
        L"ms-settings:storagesense",
        nullptr,
        nullptr,
        "harddrive",
        false,
        false,
    },
    {
        "storagesense",
        "search.cmd.storagesense",
        "Storage Sense",
        "存储感知",
        "ms-settings:storagesense-map",
        "storagesense storage sense cleanup cunchu ganzhi cccz 存储感知 自动清理",
        L"ms-settings:storagesense-map",
        nullptr,
        nullptr,
        "harddrive",
        false,
        false,
    },
    {
        "multitasking",
        "search.cmd.multitasking",
        "Multitasking",
        "多任务处理",
        "ms-settings:multitasking",
        "multitasking snap windows desktops duorenwu drw 多任务 多任务处理 贴靠 虚拟桌面",
        L"ms-settings:multitasking",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "clipboard",
        "search.cmd.clipboard",
        "Clipboard Settings",
        "剪贴板设置",
        "ms-settings:clipboard",
        "clipboard history sync jiantieban jtb 剪贴板 剪贴板历史 同步",
        L"ms-settings:clipboard",
        nullptr,
        nullptr,
        "filetext",
        false,
        false,
    },
    {
        "about",
        "search.cmd.about",
        "About Your PC",
        "关于本机",
        "ms-settings:about",
        "about pc info system specs guanyu gy 关于 关于本机 设备规格 系统信息",
        L"ms-settings:about",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "bluetooth",
        "search.cmd.bluetooth",
        "Bluetooth & Devices",
        "蓝牙和设备",
        "ms-settings:bluetooth",
        "bluetooth bt lanya ly 蓝牙 蓝牙设置 蓝牙设备",
        L"ms-settings:bluetooth",
        nullptr,
        nullptr,
        "network",
        false,
        false,
    },
    {
        "networkstatus",
        "search.cmd.networkstatus",
        "Network Status",
        "网络状态",
        "ms-settings:network-status",
        "networkstatus network status internet wangluo zhuangtai wlzt 网络 网络状态 网络和Internet",
        L"ms-settings:network-status",
        nullptr,
        nullptr,
        "network",
        false,
        false,
    },
    {
        "wifi",
        "search.cmd.wifi",
        "Wi-Fi Settings",
        "Wi-Fi 设置",
        "ms-settings:network-wifi",
        "wifi wi-fi wireless wlan wuxian wx 无线 无线网络 无线网",
        L"ms-settings:network-wifi",
        nullptr,
        nullptr,
        "network",
        false,
        false,
    },
    {
        "wifisettings",
        "search.cmd.wifisettings",
        "Manage Known Networks",
        "管理已知网络",
        "ms-settings:network-wifisettings",
        "wifisettings knownnetworks known networks saved-networks yizhi yzwl 已知网络 管理已知网络 保存的网络",
        L"ms-settings:network-wifisettings",
        nullptr,
        nullptr,
        "network",
        false,
        false,
    },
    {
        "vpn",
        "search.cmd.vpn",
        "VPN Settings",
        "VPN 设置",
        "ms-settings:network-vpn",
        "vpn virtual private network zhuanyong zywl 虚拟专用网络 VPN连接",
        L"ms-settings:network-vpn",
        nullptr,
        nullptr,
        "network",
        false,
        false,
    },
    {
        "proxy",
        "search.cmd.proxy",
        "Proxy Settings",
        "代理设置",
        "ms-settings:network-proxy",
        "proxy daili dl 代理 代理服务器 代理设置",
        L"ms-settings:network-proxy",
        nullptr,
        nullptr,
        "network",
        false,
        false,
    },
    {
        "airplanemode",
        "search.cmd.airplanemode",
        "Airplane Mode",
        "飞行模式",
        "ms-settings:network-airplanemode",
        "airplanemode airplane mode flight feixing fxms 飞行模式 飞行",
        L"ms-settings:network-airplanemode",
        nullptr,
        nullptr,
        "network",
        false,
        false,
    },
    {
        "mobilehotspot",
        "search.cmd.mobilehotspot",
        "Mobile Hotspot",
        "移动热点",
        "ms-settings:network-mobilehotspot",
        "mobilehotspot mobile hotspot tethering yidong redian ydrd 移动热点 热点 共享网络",
        L"ms-settings:network-mobilehotspot",
        nullptr,
        nullptr,
        "network",
        false,
        false,
    },
    {
        "datausage",
        "search.cmd.datausage",
        "Data Usage",
        "流量使用情况",
        "ms-settings:datausage",
        "datausage data usage traffic liuliang ll 流量 流量使用 数据使用",
        L"ms-settings:datausage",
        nullptr,
        nullptr,
        "activity",
        false,
        false,
    },
    {
        "cellular",
        "search.cmd.cellular",
        "Cellular Settings",
        "蜂窝网络设置",
        "ms-settings:network-cellular",
        "cellular mobile broadband 4g 5g fengwo fw 蜂窝 蜂窝网络 移动网络",
        L"ms-settings:network-cellular",
        nullptr,
        nullptr,
        "network",
        false,
        false,
    },
    {
        "ethernet",
        "search.cmd.ethernet",
        "Ethernet Settings",
        "以太网设置",
        "ms-settings:network-ethernet",
        "ethernet lan wired yitaiwang ytw 以太网 有线网络 有线",
        L"ms-settings:network-ethernet",
        nullptr,
        nullptr,
        "network",
        false,
        false,
    },
    {
        "networkadvanced",
        "search.cmd.networkadvanced",
        "Advanced Network Settings",
        "高级网络设置",
        "ms-settings:network-advancedsettings",
        "networkadvanced advanced network settings adapter gaiji wl gjwl 高级网络设置 网络适配器",
        L"ms-settings:network-advancedsettings",
        nullptr,
        nullptr,
        "network",
        false,
        false,
    },
    {
        "appsfeatures",
        "search.cmd.appsfeatures",
        "Apps & Features",
        "应用和功能",
        "ms-settings:appsfeatures",
        "appsfeatures apps features installed programs yingyong yyg 应用 应用和功能 已安装应用",
        L"ms-settings:appsfeatures",
        nullptr,
        nullptr,
        "wrench",
        false,
        false,
    },
    {
        "defaultapps",
        "search.cmd.defaultapps",
        "Default Apps",
        "默认应用",
        "ms-settings:defaultapps",
        "defaultapps default apps associations moren yingyong mryy 默认应用 默认程序 文件关联",
        L"ms-settings:defaultapps",
        nullptr,
        nullptr,
        "wrench",
        false,
        false,
    },
    {
        "optionalfeatures",
        "search.cmd.optionalfeatures",
        "Optional Features",
        "可选功能",
        "ms-settings:optionalfeatures",
        "optionalfeatures optional features windows features kezhuangongneng kxgn 可选功能 添加功能",
        L"ms-settings:optionalfeatures",
        nullptr,
        nullptr,
        "wrench",
        false,
        false,
    },
    {
        "fonts",
        "search.cmd.fonts",
        "Font Settings",
        "字体设置",
        "ms-settings:fonts",
        "fonts font ziti zt 字体 字体设置 安装字体",
        L"ms-settings:fonts",
        nullptr,
        nullptr,
        "filetext",
        false,
        false,
    },
    {
        "regionformatting",
        "search.cmd.regionformatting",
        "Region Settings",
        "区域设置",
        "ms-settings:regionformatting",
        "regionformatting region formatting regional quyu qy 区域 区域格式 国家或地区",
        L"ms-settings:regionformatting",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "regionlanguage",
        "search.cmd.regionlanguage",
        "Language Settings",
        "语言设置",
        "ms-settings:regionlanguage",
        "regionlanguage language regional yuyan yu-yan 语言 语言设置 显示语言 输入法",
        L"ms-settings:regionlanguage",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "dateandtime",
        "search.cmd.dateandtime",
        "Date & Time Settings",
        "日期和时间设置",
        "ms-settings:dateandtime",
        "dateandtime date time timezone riqi shijian rqsj 日期 时间 日期和时间 时区",
        L"ms-settings:dateandtime",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "speech",
        "search.cmd.speech",
        "Speech Settings",
        "语音设置",
        "ms-settings:speech",
        "speech voice recognition text-to-speech yuyin yy 语音 语音识别 语音设置",
        L"ms-settings:speech",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "privacy",
        "search.cmd.privacy",
        "Privacy (General)",
        "隐私（常规）",
        "ms-settings:privacy",
        "privacy general privacy options yinsi yszx 隐私 隐私设置 常规",
        L"ms-settings:privacy",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "privacylocation",
        "search.cmd.privacylocation",
        "Location Privacy",
        "位置隐私",
        "ms-settings:privacy-location",
        "privacylocation privacy location gps weizhi wz 位置 位置隐私 定位",
        L"ms-settings:privacy-location",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "privacycamera",
        "search.cmd.privacycamera",
        "Camera Privacy",
        "相机隐私",
        "ms-settings:privacy-webcam",
        "privacycamera privacy camera webcam shexiangtou sxt 相机 摄像头 相机隐私",
        L"ms-settings:privacy-webcam",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "privacymicrophone",
        "search.cmd.privacymicrophone",
        "Microphone Privacy",
        "麦克风隐私",
        "ms-settings:privacy-microphone",
        "privacymicrophone privacy microphone mic maikefeng mkf 麦克风 麦克风隐私",
        L"ms-settings:privacy-microphone",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "privacynotifications",
        "search.cmd.privacynotifications",
        "Notifications Privacy",
        "通知隐私",
        "ms-settings:privacy-notifications",
        "privacynotifications privacy notifications tongzhi yinsi 通知隐私 通知权限",
        L"ms-settings:privacy-notifications",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "privacyaccountinfo",
        "search.cmd.privacyaccountinfo",
        "Account Info Privacy",
        "账户信息隐私",
        "ms-settings:privacy-accountinfo",
        "privacyaccountinfo privacy account info zhanghu yinsi 账户信息 账户信息隐私",
        L"ms-settings:privacy-accountinfo",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "privacycontacts",
        "search.cmd.privacycontacts",
        "Contacts Privacy",
        "联系人隐私",
        "ms-settings:privacy-contacts",
        "privacycontacts privacy contacts lianxiren lxr 联系人 联系人隐私",
        L"ms-settings:privacy-contacts",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "privacycalendar",
        "search.cmd.privacycalendar",
        "Calendar Privacy",
        "日历隐私",
        "ms-settings:privacy-calendar",
        "privacycalendar privacy calendar rili rl 日历 日历隐私",
        L"ms-settings:privacy-calendar",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "privacycallhistory",
        "search.cmd.privacycallhistory",
        "Call History Privacy",
        "通话记录隐私",
        "ms-settings:privacy-callhistory",
        "privacycallhistory privacy call history tonghua jilu thjl 通话记录 通话历史",
        L"ms-settings:privacy-callhistory",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "privacyemail",
        "search.cmd.privacyemail",
        "Email Privacy",
        "电子邮件隐私",
        "ms-settings:privacy-email",
        "privacyemail privacy email mail youjian yj 电子邮件 邮件隐私",
        L"ms-settings:privacy-email",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "privacytasks",
        "search.cmd.privacytasks",
        "Tasks Privacy",
        "任务隐私",
        "ms-settings:privacy-tasks",
        "privacytasks privacy tasks renwu rw 任务 任务隐私",
        L"ms-settings:privacy-tasks",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "privacymessaging",
        "search.cmd.privacymessaging",
        "Messaging Privacy",
        "消息隐私",
        "ms-settings:privacy-messaging",
        "privacymessaging privacy messaging sms duanxin dx 消息 短信 消息隐私",
        L"ms-settings:privacy-messaging",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "privacyradios",
        "search.cmd.privacyradios",
        "Radios Privacy",
        "无线电隐私",
        "ms-settings:privacy-radios",
        "privacyradios privacy radios wuxiandian wxdy 无线电 无线电隐私",
        L"ms-settings:privacy-radios",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "privacyotherdevices",
        "search.cmd.privacyotherdevices",
        "Other Devices Privacy",
        "其他设备隐私",
        "ms-settings:privacy-customdevices",
        "privacyotherdevices privacy other devices qita shebei qtsb 其他设备 其他设备隐私",
        L"ms-settings:privacy-customdevices",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "privacyfeedback",
        "search.cmd.privacyfeedback",
        "Diagnostics & Feedback Privacy",
        "诊断和反馈隐私",
        "ms-settings:privacy-feedback",
        "privacyfeedback privacy feedback diagnostics zhenduan fankui zdfk 反馈 诊断 诊断和反馈",
        L"ms-settings:privacy-feedback",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "privacybackgroundapps",
        "search.cmd.privacybackgroundapps",
        "Background Apps Privacy",
        "后台应用隐私",
        "ms-settings:privacy-backgroundapps",
        "privacybackgroundapps privacy background apps houtai yingyong htyy 后台应用 后台应用隐私",
        L"ms-settings:privacy-backgroundapps",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "privacyappdiagnostics",
        "search.cmd.privacyappdiagnostics",
        "App Diagnostics Privacy",
        "应用诊断隐私",
        "ms-settings:privacy-appdiagnostics",
        "privacyappdiagnostics privacy app diagnostics yingyong zhenduan yyzd 应用诊断 应用诊断隐私",
        L"ms-settings:privacy-appdiagnostics",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "privacydocuments",
        "search.cmd.privacydocuments",
        "Documents Library Access",
        "文档库访问权限",
        "ms-settings:privacy-documents",
        "privacydocuments privacy documents library wendang wd 文档 文档库 文档访问",
        L"ms-settings:privacy-documents",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "privacydownloads",
        "search.cmd.privacydownloads",
        "Downloads Folder Access",
        "下载文件夹访问权限",
        "ms-settings:privacy-downloads",
        "privacydownloads privacy downloads folder xiazai xz 下载 下载文件夹",
        L"ms-settings:privacy-downloads",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "privacymusic",
        "search.cmd.privacymusic",
        "Music Library Access",
        "音乐库访问权限",
        "ms-settings:privacy-musiclibrary",
        "privacymusic privacy music library yinyue 音乐 音乐库 音乐访问",
        L"ms-settings:privacy-musiclibrary",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "privacypictures",
        "search.cmd.privacypictures",
        "Pictures Library Access",
        "图片库访问权限",
        "ms-settings:privacy-pictures",
        "privacypictures privacy pictures library tupian tp 图片 图片库 图片访问",
        L"ms-settings:privacy-pictures",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "privacyvideos",
        "search.cmd.privacyvideos",
        "Videos Library Access",
        "视频库访问权限",
        "ms-settings:privacy-videos",
        "privacyvideos privacy videos library shipin 视频 视频库 视频访问",
        L"ms-settings:privacy-videos",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "privacyfilesystem",
        "search.cmd.privacyfilesystem",
        "File System Access",
        "文件系统访问权限",
        "ms-settings:privacy-broadfilesystemaccess",
        "privacyfilesystem privacy file system access wenjian xitong wjxt 文件系统 文件系统访问",
        L"ms-settings:privacy-broadfilesystemaccess",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "windowsdefender",
        "search.cmd.windowsdefender",
        "Windows Security (Defender)",
        "Windows 安全中心",
        "ms-settings:windowsdefender",
        "windowsdefender defender security virus anquan zhongxin aqzx 安全中心 Windows安全 病毒防护",
        L"ms-settings:windowsdefender",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "activation",
        "search.cmd.activation",
        "Windows Activation",
        "Windows 激活",
        "ms-settings:activation",
        "activation activate license jihuo jh 激活 产品密钥 Windows激活",
        L"ms-settings:activation",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "findmydevice",
        "search.cmd.findmydevice",
        "Find My Device",
        "查找我的设备",
        "ms-settings:findmydevice",
        "findmydevice find my device locate chazhao wdsb 查找设备 查找我的设备",
        L"ms-settings:findmydevice",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "developers",
        "search.cmd.developers",
        "For Developers",
        "开发者选项",
        "ms-settings:developers",
        "developers developer mode dev kaifazhe kfz 开发者 开发者选项 开发人员模式",
        L"ms-settings:developers",
        nullptr,
        nullptr,
        "wrench",
        false,
        false,
    },
    {
        "nearbysharing",
        "search.cmd.nearbysharing",
        "Nearby Sharing",
        "就近共享",
        "ms-settings:crossdevice",
        "nearbysharing nearby sharing cross device share jinju gongxiang jjgx 就近共享 共享 跨设备",
        L"ms-settings:crossdevice",
        nullptr,
        nullptr,
        "network",
        false,
        false,
    },
    {
        "touchpad",
        "search.cmd.touchpad",
        "Touchpad Settings",
        "触摸板设置",
        "ms-settings:devices-touchpad",
        "touchpad trackpad chumoban cmb 触摸板 触控板 触摸板设置",
        L"ms-settings:devices-touchpad",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "mouse",
        "search.cmd.mouse",
        "Mouse Settings",
        "鼠标设置",
        "ms-settings:mousetouchpad",
        "mouse pointer cursor shubiao sb 鼠标 鼠标设置 指针",
        L"ms-settings:mousetouchpad",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "typing",
        "search.cmd.typing",
        "Typing Settings",
        "输入设置",
        "ms-settings:devices-typing",
        "typing text suggestions autocorrect shuru sr 输入 键入 输入设置",
        L"ms-settings:devices-typing",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "pen",
        "search.cmd.pen",
        "Pen & Windows Ink",
        "笔和 Windows Ink",
        "ms-settings:pen",
        "pen windows ink stylus shubian 手写笔 触控笔 笔和Windows Ink",
        L"ms-settings:pen",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "autoplay",
        "search.cmd.autoplay",
        "AutoPlay Settings",
        "自动播放设置",
        "ms-settings:autoplay",
        "autoplay auto play zidong bozfang zdbf 自动播放",
        L"ms-settings:autoplay",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "usb",
        "search.cmd.usb",
        "USB Settings",
        "USB 设置",
        "ms-settings:usb",
        "usb settings connector notification usbsettings 连接器通知 USB设置",
        L"ms-settings:usb",
        nullptr,
        nullptr,
        "cpu",
        false,
        false,
    },
    {
        "project",
        "search.cmd.project",
        "Projecting to This PC",
        "投影到此电脑",
        "ms-settings:project",
        "project projecting display wireless projection touying ty 投影 投影到此电脑 投屏",
        L"ms-settings:project",
        nullptr,
        nullptr,
        "monitor",
        false,
        false,
    },
    {
        "colors",
        "search.cmd.colors",
        "Color Settings",
        "颜色设置",
        "ms-settings:colors",
        "colors color theme accent yanse ys 颜色 颜色设置 主题色",
        L"ms-settings:colors",
        nullptr,
        nullptr,
        "monitor",
        false,
        false,
    },
    {
        "themes",
        "search.cmd.themes",
        "Themes Settings",
        "主题设置",
        "ms-settings:themes",
        "themes theme wallpaper zhuti zt 主题 主题设置 壁纸",
        L"ms-settings:themes",
        nullptr,
        nullptr,
        "monitor",
        false,
        false,
    },
    {
        "lockscreen",
        "search.cmd.lockscreen",
        "Lock Screen Settings",
        "锁屏界面设置",
        "ms-settings:lockscreen",
        "lockscreen lock screen suoping jiemian spjm 锁屏界面 锁屏背景 锁屏设置",
        L"ms-settings:lockscreen",
        nullptr,
        nullptr,
        "monitor",
        false,
        false,
    },
    {
        "taskbar",
        "search.cmd.taskbar",
        "Taskbar Settings",
        "任务栏设置",
        "ms-settings:taskbar",
        "taskbar renwulan rwl 任务栏 任务栏设置",
        L"ms-settings:taskbar",
        nullptr,
        nullptr,
        "monitor",
        false,
        false,
    },
    {
        "start",
        "search.cmd.start",
        "Start Menu Settings",
        "开始菜单设置",
        "ms-settings:personalization-start",
        "start menu startmenu kaishi ks 开始 开始菜单 开始菜单设置",
        L"ms-settings:personalization-start",
        nullptr,
        nullptr,
        "monitor",
        false,
        false,
    },
    {
        "background",
        "search.cmd.background",
        "Background Settings",
        "背景设置",
        "ms-settings:personalization-background",
        "background wallpaper beijing bj 背景 壁纸 背景设置",
        L"ms-settings:personalization-background",
        nullptr,
        nullptr,
        "monitor",
        false,
        false,
    },
    {
        "personalization",
        "search.cmd.personalization",
        "Personalization",
        "个性化设置",
        "ms-settings:personalization",
        "personalization personalization settings gexinghua gxh 个性化 个性化设置",
        L"ms-settings:personalization",
        nullptr,
        nullptr,
        "monitor",
        false,
        false,
    },
    {
        "personalizationcolors",
        "search.cmd.personalizationcolors",
        "Personalization Colors",
        "个性化颜色",
        "ms-settings:personalization-colors",
        "personalizationcolors personalization colors gexinghua yanse gxys 个性化颜色 强调色",
        L"ms-settings:personalization-colors",
        nullptr,
        nullptr,
        "monitor",
        false,
        false,
    },
    {
        "tablet",
        "search.cmd.tablet",
        "Tablet Mode",
        "平板模式",
        "ms-settings:tablet",
        "tablet tablet mode pingban pb 平板 平板模式",
        L"ms-settings:tablet",
        nullptr,
        nullptr,
        "monitor",
        false,
        false,
    },
    {
        "gamemode",
        "search.cmd.gamemode",
        "Game Mode",
        "游戏模式",
        "ms-settings:gaming-gamemode",
        "gamemode gaming game mode youxi yx 游戏 游戏模式",
        L"ms-settings:gaming-gamemode",
        nullptr,
        nullptr,
        "activity",
        false,
        false,
    },
    {
        "gamebar",
        "search.cmd.gamebar",
        "Xbox Game Bar",
        "Xbox Game Bar",
        "ms-settings:gaming-gamebar",
        "gamebar xbox game bar youxi lan yxl 游戏栏 游戏录屏",
        L"ms-settings:gaming-gamebar",
        nullptr,
        nullptr,
        "activity",
        false,
        false,
    },
    {
        "capture",
        "search.cmd.capture",
        "Captures (Screen Recording)",
        "捕获（屏幕录制）",
        "ms-settings:gaming-gamedvr",
        "capture captures recording gamedvr screen recording buhuo lz 捕获 录屏 屏幕录制",
        L"ms-settings:gaming-gamedvr",
        nullptr,
        nullptr,
        "activity",
        false,
        false,
    },
    {
        "broadcasting",
        "search.cmd.broadcasting",
        "Broadcasting Settings",
        "广播设置",
        "ms-settings:gaming-broadcasting",
        "broadcasting broadcast live stream guangbo gb 广播 直播 广播设置",
        L"ms-settings:gaming-broadcasting",
        nullptr,
        nullptr,
        "activity",
        false,
        false,
    },
    {
        "camera",
        "search.cmd.camera",
        "Camera Settings",
        "相机设置",
        "ms-settings:camera",
        "camera webcam shexiangtou sxt 相机 相机设置 摄像头",
        L"ms-settings:camera",
        nullptr,
        nullptr,
        "monitor",
        false,
        false,
    },
    {
        "signinoptions",
        "search.cmd.signinoptions",
        "Sign-in Options",
        "登录选项",
        "ms-settings:signinoptions",
        "signinoptions sign in options login pin password windows hello denglu dl 登录 登录选项 密码",
        L"ms-settings:signinoptions",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "yourinfo",
        "search.cmd.yourinfo",
        "Your Info",
        "你的信息",
        "ms-settings:yourinfo",
        "yourinfo your info account profile zhanghu xx 账户 你的信息 个人信息",
        L"ms-settings:yourinfo",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "emailaccounts",
        "search.cmd.emailaccounts",
        "Email & Accounts",
        "电子邮件和账户",
        "ms-settings:emailandaccounts",
        "emailaccounts email accounts youjian zhanghu yj 电子邮件 账户 电子邮件和账户",
        L"ms-settings:emailandaccounts",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "otherusers",
        "search.cmd.otherusers",
        "Family & Other Users",
        "家庭和其他用户",
        "ms-settings:otherusers",
        "otherusers family other users jiating qita yonghu jt 家庭 其他用户 家庭和其他用户",
        L"ms-settings:otherusers",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "sync",
        "search.cmd.sync",
        "Sync Your Settings",
        "同步你的设置",
        "ms-settings:sync",
        "sync sync settings tongbu tb 同步 同步设置",
        L"ms-settings:sync",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "backup",
        "search.cmd.backup",
        "Backup Settings",
        "备份设置",
        "ms-settings:backup",
        "backup file history restore beifen bf 备份 备份设置 还原",
        L"ms-settings:backup",
        nullptr,
        nullptr,
        "harddrive",
        false,
        false,
    },
    {
        "recovery",
        "search.cmd.recovery",
        "Recovery Settings",
        "恢复设置",
        "ms-settings:recovery",
        "recovery reset troubleshoot huifu hf 恢复 恢复设置 重置此电脑",
        L"ms-settings:recovery",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "windowsinsider",
        "search.cmd.windowsinsider",
        "Windows Insider Program",
        "Windows 预览体验计划",
        "ms-settings:windowsinsider",
        "windowsinsider insider preview beta yulan tiyan ylty 预览体验 预览体验计划",
        L"ms-settings:windowsinsider",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "windowssecurity",
        "search.cmd.windowssecurity",
        "Windows Security Settings",
        "Windows 安全设置",
        "ms-settings:windowssecurity",
        "windowssecurity windows security anquan aq 安全设置 Windows安全设置",
        L"ms-settings:windowssecurity",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "deviceencryption",
        "search.cmd.deviceencryption",
        "Device Encryption",
        "设备加密",
        "ms-settings:deviceencryption",
        "deviceencryption device encryption bitlocker shebei jiami sbjm 设备加密 加密",
        L"ms-settings:deviceencryption",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "maps",
        "search.cmd.maps",
        "Offline Maps",
        "离线地图",
        "ms-settings:maps",
        "maps offline maps map lixian ditu lxdt 地图 离线地图",
        L"ms-settings:maps",
        nullptr,
        nullptr,
        "network",
        false,
        false,
    },
    {
        "printers",
        "search.cmd.printers",
        "Printers & Scanners",
        "打印机和扫描仪",
        "ms-settings:printers",
        "printers printer scanner print dayinji dyj 打印机 扫描仪 打印机和扫描仪",
        L"ms-settings:printers",
        nullptr,
        nullptr,
        "wrench",
        false,
        false,
    },
    {
        "searchsettings",
        "search.cmd.searchsettings",
        "Search Settings",
        "搜索设置",
        "ms-settings:search",
        "searchsettings search settings search permissions sousuo ss 搜索 搜索设置 搜索权限",
        L"ms-settings:search",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "deliveryoptimization",
        "search.cmd.deliveryoptimization",
        "Delivery Optimization",
        "传递优化",
        "ms-settings:delivery-optimization",
        "deliveryoptimization delivery optimization updates chuandi youhua cd yh 传递优化 更新下载",
        L"ms-settings:delivery-optimization",
        nullptr,
        nullptr,
        "network",
        false,
        false,
    },
    {
        "windowsupdatehistory",
        "search.cmd.windowsupdatehistory",
        "Windows Update History",
        "Windows 更新历史记录",
        "ms-settings:windowsupdate-history",
        "windowsupdatehistory update history gengxin lishi gxls 更新历史 更新记录",
        L"ms-settings:windowsupdate-history",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "windowsupdateoptional",
        "search.cmd.windowsupdateoptional",
        "Optional Updates",
        "可选更新",
        "ms-settings:windowsupdate-optionalupdates",
        "windowsupdateoptional optional updates driver updates kexuan gengxin kxgx 可选更新 驱动更新",
        L"ms-settings:windowsupdate-optionalupdates",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "windowsupdatehours",
        "search.cmd.windowsupdatehours",
        "Active Hours",
        "使用时段（更新时间）",
        "ms-settings:windowsupdate-activehours",
        "windowsupdatehours active hours update time shiyong shiduan sysd 使用时段 更新时间",
        L"ms-settings:windowsupdate-activehours",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "powercfg",
        "search.cmd.powercfg",
        "Power Options",
        "电源选项",
        "powercfg.cpl",
        "powercfg powercfg.cpl power options energy plan dianyuan xuanxiang dyxx 电源选项 电源计划 高性能",
        L"powercfg.cpl",
        nullptr,
        nullptr,
        "sliders",
        false,
        false,
    },
    {
        "timedate",
        "search.cmd.timedate",
        "Date and Time (Control Panel)",
        "日期和时间",
        "timedate.cpl",
        "timedate timedate.cpl date time clock riqi shijian rqsj 日期和时间 时间 时区",
        L"timedate.cpl",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "desk",
        "search.cmd.desk",
        "Display (Control Panel)",
        "显示（控制面板）",
        "desk.cpl",
        "desk desk.cpl screen resolution display xianshi fenbianlv xs 显示 分辨率 屏幕",
        L"desk.cpl",
        nullptr,
        nullptr,
        "monitor",
        false,
        false,
    },
    {
        "main",
        "search.cmd.main",
        "Mouse Properties",
        "鼠标属性",
        "main.cpl",
        "main main.cpl mouse properties pointer shubiao shuxing sbsx 鼠标属性 鼠标",
        L"main.cpl",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "mmsys",
        "search.cmd.mmsys",
        "Sound Control Panel",
        "声音（控制面板）",
        "mmsys.cpl",
        "mmsys mmsys.cpl sound control panel audio devices shengyin mianban symb 声音控制面板 音频设备 播放设备",
        L"mmsys.cpl",
        nullptr,
        nullptr,
        "sliders",
        false,
        false,
    },
    {
        "intl",
        "search.cmd.intl",
        "Region (Control Panel)",
        "区域（控制面板）",
        "intl.cpl",
        "intl intl.cpl region language formats quyu yuyan qy 区域 区域和语言 格式",
        L"intl.cpl",
        nullptr,
        nullptr,
        "settings",
        false,
        false,
    },
    {
        "firewallcpl",
        "search.cmd.firewallcpl",
        "Windows Firewall (Control Panel)",
        "Windows 防火墙（控制面板）",
        "firewall.cpl",
        "firewallcpl firewall.cpl windows firewall fanghuoqiang fhq 防火墙 防火墙设置",
        L"firewall.cpl",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "wscui",
        "search.cmd.wscui",
        "Security and Maintenance",
        "安全和维护",
        "wscui.cpl",
        "wscui wscui.cpl security maintenance action center anquan weihu aqwh 安全和维护 安全中心 操作中心",
        L"wscui.cpl",
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "hdwwiz",
        "search.cmd.hdwwiz",
        "Add Hardware Wizard",
        "添加硬件",
        "hdwwiz.cpl",
        "hdwwiz hdwwiz.cpl add hardware device wizard tianjia yingjian tjyj 添加硬件 硬件向导",
        L"hdwwiz.cpl",
        nullptr,
        nullptr,
        "cpu",
        true,
        false,
    },
    {
        "joy",
        "search.cmd.joy",
        "Game Controllers",
        "游戏控制器",
        "joy.cpl",
        "joy joy.cpl game controllers joystick gamepad youxi kongzhiqi yxkzq 游戏控制器 手柄 游戏手柄",
        L"joy.cpl",
        nullptr,
        nullptr,
        "activity",
        false,
        false,
    },
    {
        "bthprops",
        "search.cmd.bthprops",
        "Bluetooth Devices (Control Panel)",
        "蓝牙设备（控制面板）",
        "bthprops.cpl",
        "bthprops bthprops.cpl bluetooth devices lanya shebei lysb 蓝牙设备 蓝牙设置",
        L"bthprops.cpl",
        nullptr,
        nullptr,
        "network",
        false,
        false,
    },
    {
        "lusrmgr",
        "search.cmd.lusrmgr",
        "Local Users and Groups",
        "本地用户和组",
        "lusrmgr.msc",
        "lusrmgr lusrmgr.msc local users groups bendi yonghu he zu bdyh 本地用户和组 用户管理",
        L"lusrmgr.msc",
        nullptr,
        nullptr,
        "shield",
        true,
        false,
    },
    {
        "dcomcnfg",
        "search.cmd.dcomcnfg",
        "Component Services",
        "组件服务",
        "dcomcnfg",
        "dcomcnfg component com dcom zujian fuwu zjfw 组件服务 COM",
        L"dcomcnfg",
        nullptr,
        nullptr,
        "settings",
        true,
        false,
    },
    {
        "msconfig",
        "search.cmd.msconfig",
        "System Configuration",
        "系统配置",
        "msconfig.exe",
        "msconfig msconfig.exe system configuration boot startup xitong peizhi xtpz 系统配置 引导 启动",
        L"msconfig.exe",
        nullptr,
        nullptr,
        "settings",
        true,
        false,
    },
    {
        "explorer",
        "search.cmd.explorer",
        "File Explorer",
        "文件资源管理器",
        "explorer.exe",
        "explorer file explorer files wenjian ziyuan guanliqi wjzyglq 文件资源管理器 资源管理器 此电脑",
        L"explorer.exe",
        nullptr,
        nullptr,
        "filetext",
        false,
        false,
    },
    {
        "snippingtool",
        "search.cmd.snippingtool",
        "Snipping Tool",
        "截图工具",
        "snippingtool.exe",
        "snippingtool snipping tool screenshot snip jietu gongju jtgj 截图 截图工具 截屏",
        L"snippingtool.exe",
        nullptr,
        nullptr,
        "monitor",
        false,
        false,
    },
    {
        "mspaint",
        "search.cmd.mspaint",
        "Paint",
        "画图",
        "mspaint.exe",
        "mspaint paint drawing huatu ht 画图 画图工具 绘图",
        L"mspaint.exe",
        nullptr,
        nullptr,
        "wrench",
        false,
        false,
    },
    {
        "magnify",
        "search.cmd.magnify",
        "Magnifier",
        "放大镜",
        "magnify.exe",
        "magnify magnifier zoom fangdajing fdj 放大镜 缩放",
        L"magnify.exe",
        nullptr,
        nullptr,
        "monitor",
        false,
        false,
    },
    {
        "osk",
        "search.cmd.osk",
        "On-Screen Keyboard",
        "屏幕键盘",
        "osk.exe",
        "osk osk.exe on-screen keyboard virtual keyboard pingmu jianpan pmjp 屏幕键盘 软键盘 虚拟键盘",
        L"osk.exe",
        nullptr,
        nullptr,
        "cpu",
        false,
        false,
    },
    {
        "fsmgmt",
        "search.cmd.fsmgmt",
        "Shared Folders",
        "共享文件夹",
        "fsmgmt.msc",
        "fsmgmt fsmgmt.msc shared folders shares gongxiang wenjianjia gxwjj 共享文件夹 共享管理",
        L"fsmgmt.msc",
        nullptr,
        nullptr,
        "network",
        true,
        false,
    },
    {
        "printmanagement",
        "search.cmd.printmanagement",
        "Print Management",
        "打印管理",
        "printmanagement.msc",
        "printmanagement print management dayin guanli dygl 打印管理 打印机管理",
        L"printmanagement.msc",
        nullptr,
        nullptr,
        "wrench",
        true,
        false,
    },
    {
        "dfrgui",
        "search.cmd.dfrgui",
        "Optimize Drives",
        "优化驱动器",
        "dfrgui.exe",
        "dfrgui optimize drives defragment trim youhua qudongqi yhqdq 优化驱动器 碎片整理 磁盘优化",
        L"dfrgui.exe",
        nullptr,
        nullptr,
        "harddrive",
        true,
        false,
    },
    {
        "dccw",
        "search.cmd.dccw",
        "Display Color Calibration",
        "显示颜色校准",
        "dccw.exe",
        "dccw display color calibration gamma xianshi yanse jiaozhun xsysz 颜色校准 显示校准 伽马",
        L"dccw.exe",
        nullptr,
        nullptr,
        "monitor",
        false,
        false,
    },
    {
        "colorcpl",
        "search.cmd.colorcpl",
        "Color Management",
        "颜色管理",
        "colorcpl.exe",
        "colorcpl color management icc profile yanse guanli ysgl 颜色管理 色彩管理",
        L"colorcpl.exe",
        nullptr,
        nullptr,
        "monitor",
        false,
        false,
    },
    {
        "cttune",
        "search.cmd.cttune",
        "ClearType Text Tuner",
        "ClearType 文本调谐器",
        "cttune.exe",
        "cttune cleartype text tuner font smoothing qingxi wenben qxwb 文本调谐器 字体清晰 清晰度",
        L"cttune.exe",
        nullptr,
        nullptr,
        "filetext",
        false,
        false,
    },
    {
        "msra",
        "search.cmd.msra",
        "Windows Remote Assistance",
        "Windows 远程协助",
        "msra.exe",
        "msra remote assistance yuancheng xiezhu ycxz 远程协助 Windows远程协助",
        L"msra.exe",
        nullptr,
        nullptr,
        "network",
        false,
        false,
    },
    {
        "psr",
        "search.cmd.psr",
        "Steps Recorder",
        "步骤记录器",
        "psr.exe",
        "psr steps recorder record buzhou jiluqi bzjlq 步骤记录器 记录步骤",
        L"psr.exe",
        nullptr,
        nullptr,
        "activity",
        false,
        false,
    },
    {
        "optionalfeaturesexe",
        "search.cmd.optionalfeaturesexe",
        "Windows Features (Classic)",
        "启用或关闭 Windows 功能",
        "optionalfeatures.exe",
        "optionalfeaturesexe optionalfeatures.exe windows features turn features on off gongneng kaiqi 功能 启用功能 Windows功能",
        L"optionalfeatures.exe",
        nullptr,
        nullptr,
        "wrench",
        true,
        false,
    },
    {
        "mute",
        "search.cmd.mute",
        "Mute / Unmute",
        "静音 / 取消静音",
        "mute: toggle system mute",
        "mute unmute jingyin jy 静音 取消静音 系统静音",
        nullptr,
        nullptr,
        nullptr,
        "sliders",
        false,
        false,
    },
    {
        "volup",
        "search.cmd.volup",
        "Volume Up",
        "音量加",
        "volume up: increase system volume",
        "volup volumeup volume up yinliangjia yinliang yl 音量 音量加 增大音量 调高音量",
        nullptr,
        nullptr,
        nullptr,
        "sliders",
        false,
        false,
    },
    {
        "voldown",
        "search.cmd.voldown",
        "Volume Down",
        "音量减",
        "volume down: decrease system volume",
        "voldown volumedown volume down yinliangjian yinliang yl 音量 音量减 减小音量 调低音量",
        nullptr,
        nullptr,
        nullptr,
        "sliders",
        false,
        false,
    },
    {
        "lock",
        "search.cmd.lock",
        "Lock Workstation",
        "锁屏",
        "lock: lock workstation",
        "lock lockworkstation suoping sp 锁屏 锁定 锁定屏幕",
        nullptr,
        nullptr,
        nullptr,
        "shield",
        false,
        false,
    },
    {
        "showdesktop",
        "search.cmd.showdesktop",
        "Show Desktop",
        "显示桌面",
        "showdesktop: show desktop",
        "showdesktop show desktop xianshizhuomian xszm 显示桌面 最小化所有窗口",
        nullptr,
        nullptr,
        nullptr,
        "monitor",
        false,
        false,
    },
    {
        "awake60",
        "search.cmd.awake60",
        "Keep Awake for 1 Hour",
        "保持唤醒 1 小时",
        "awake60: keep system awake for 60 minutes",
        "awake60 keepawake awake stayawake baochi huanxing bchx 保持唤醒 唤醒 保持亮屏",
        nullptr,
        nullptr,
        nullptr,
        "activity",
        false,
        false,
    },
    {
        "awakeoff",
        "search.cmd.awakeoff",
        "Stop Keeping Awake",
        "取消保持唤醒",
        "awakeoff: cancel keep-awake",
        "awakeoff stopawake cancelawake quxiao huanxing qxhx 取消保持唤醒 恢复休眠",
        nullptr,
        nullptr,
        nullptr,
        "activity",
        false,
        false,
    },
}};

std::string toLowerAscii(std::string_view s) {
    std::string out(s);
    for (char& ch : out) {
        if (ch >= 'A' && ch <= 'Z') {
            ch = static_cast<char>(ch + ('a' - 'A'));
        }
    }
    return out;
}

std::string_view trimView(std::string_view sv) noexcept {
    while (!sv.empty() && std::isspace(static_cast<unsigned char>(sv.front()))) sv.remove_prefix(1);
    while (!sv.empty() && std::isspace(static_cast<unsigned char>(sv.back()))) sv.remove_suffix(1);
    return sv;
}

std::vector<std::string> splitLowerTokens(std::string_view text) {
    std::vector<std::string> tokens;
    size_t i = 0;
    while (i < text.size()) {
        while (i < text.size() && std::isspace(static_cast<unsigned char>(text[i]))) ++i;
        if (i >= text.size()) break;
        const size_t start = i;
        while (i < text.size() && !std::isspace(static_cast<unsigned char>(text[i]))) ++i;
        tokens.push_back(toLowerAscii(text.substr(start, i - start)));
    }
    return tokens;
}

bool launchShellExecute(const wchar_t* verb, const wchar_t* file, const wchar_t* params) noexcept {
    if (!file || file[0] == L'\0') return false;
    SHELLEXECUTEINFOW sei{};
    sei.cbSize = sizeof(sei);
    sei.fMask = SEE_MASK_FLAG_NO_UI;
    sei.lpVerb = verb;
    sei.lpFile = file;
    sei.lpParameters = params;
    sei.nShow = SW_SHOWNORMAL;
    return ShellExecuteExW(&sei) != FALSE;
}

// ── 安全系统动作（execFile == nullptr）：仅作用于当前用户会话，绝不触发关机/重启/睡眠 ──
void pressVirtualKey(WORD vk) noexcept {
    keybd_event(static_cast<BYTE>(vk), 0, 0, 0);
    keybd_event(static_cast<BYTE>(vk), 0, KEYEVENTF_KEYUP, 0);
}

bool toggleShowDesktop() noexcept {
    keybd_event(static_cast<BYTE>(VK_LWIN), 0, 0, 0);
    keybd_event(static_cast<BYTE>('D'), 0, 0, 0);
    keybd_event(static_cast<BYTE>('D'), 0, KEYEVENTF_KEYUP, 0);
    keybd_event(static_cast<BYTE>(VK_LWIN), 0, KEYEVENTF_KEYUP, 0);
    return true;
}

// SetThreadExecutionState 是线程级状态：由独立后台线程持有 ES_CONTINUOUS，
// 在 awakeoff 或 1 小时到期后由该线程自行恢复 ES_CONTINUOUS 并退出。
class KeepAwakeController final {
public:
    bool start(std::chrono::milliseconds duration) noexcept {
        try {
            std::lock_guard<std::mutex> lock(m_mutex);
            stopLocked();
            HANDLE stopEvent = CreateEventW(nullptr, TRUE, FALSE, nullptr);
            if (stopEvent == nullptr) return false;
            m_stopEvent = stopEvent;
            m_worker = std::thread([stopEvent, duration]() noexcept {
                SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED);
                const auto durationMs = duration.count();
                const DWORD waitMs = (durationMs > 0 && durationMs <= static_cast<decltype(durationMs)>(MAXDWORD))
                    ? static_cast<DWORD>(durationMs)
                    : MAXDWORD;
                WaitForSingleObject(stopEvent, waitMs);
                SetThreadExecutionState(ES_CONTINUOUS);
            });
            return true;
        } catch (...) {
            return false;
        }
    }

    bool stop() noexcept {
        try {
            std::lock_guard<std::mutex> lock(m_mutex);
            stopLocked();
            return true;
        } catch (...) {
            return false;
        }
    }

private:
    void stopLocked() noexcept {
        if (m_stopEvent != nullptr) {
            SetEvent(m_stopEvent);
        }
        if (m_worker.joinable()) {
            m_worker.join();
        }
        if (m_stopEvent != nullptr) {
            CloseHandle(m_stopEvent);
            m_stopEvent = nullptr;
        }
    }

    std::mutex m_mutex;
    HANDLE m_stopEvent = nullptr;
    std::thread m_worker;
};

KeepAwakeController& keepAwakeController() noexcept {
    static KeepAwakeController controller;
    return controller;
}

// 安全系统动作白名单（全部非破坏性）：返回 false 表示该 id 不是安全动作或执行失败。
bool executeSafeSystemAction(std::string_view id) noexcept {
    if (id == "mute") {
        pressVirtualKey(VK_VOLUME_MUTE);
        return true;
    }
    if (id == "volup") {
        pressVirtualKey(VK_VOLUME_UP);
        return true;
    }
    if (id == "voldown") {
        pressVirtualKey(VK_VOLUME_DOWN);
        return true;
    }
    if (id == "lock") {
        return LockWorkStation() != FALSE;
    }
    if (id == "showdesktop") {
        return toggleShowDesktop();
    }
    if (id == "awake60") {
        return keepAwakeController().start(std::chrono::milliseconds(60 * 60 * 1000));
    }
    if (id == "awakeoff") {
        return keepAwakeController().stop();
    }
    return false;
}

}  // namespace

std::span<const SystemCommandSpec> SystemCommandCatalog::allCommands() noexcept {
    return std::span<const SystemCommandSpec>(kBuiltinCommands.data(), kBuiltinCommands.size());
}

const SystemCommandSpec* SystemCommandCatalog::findById(std::string_view commandId) noexcept {
    if (commandId.empty() || commandId.size() > 64) return nullptr;
    for (const auto& cmd : kBuiltinCommands) {
        const std::string_view idView(cmd.id);
        if (idView.size() != commandId.size()) continue;
        bool equal = true;
        for (size_t i = 0; i < idView.size(); ++i) {
            const char c = (commandId[i] >= 'A' && commandId[i] <= 'Z')
                ? static_cast<char>(commandId[i] + ('a' - 'A'))
                : commandId[i];
            if (idView[i] != c) {
                equal = false;
                break;
            }
        }
        if (equal) return &cmd;
    }
    return nullptr;
}

std::string SystemCommandCatalog::extractCommandIdFromUri(std::string_view uri) noexcept {
    constexpr std::string_view kPrefix = "cmd://";
    if (uri.size() <= kPrefix.size() || uri.size() > 80) return {};
    for (size_t i = 0; i < kPrefix.size(); ++i) {
        const char c = (uri[i] >= 'A' && uri[i] <= 'Z') ? static_cast<char>(uri[i] + ('a' - 'A')) : uri[i];
        if (c != kPrefix[i]) return {};
    }
    const std::string_view rawId = uri.substr(kPrefix.size());
    if (rawId.empty() || rawId.size() > 64) return {};
    std::string clean;
    clean.reserve(rawId.size());
    for (char ch : rawId) {
        const char low = (ch >= 'A' && ch <= 'Z') ? static_cast<char>(ch + ('a' - 'A')) : ch;
        const bool ok = (low >= 'a' && low <= 'z') || (low >= '0' && low <= '9') || low == '_' || low == '-';
        if (!ok) return {};
        clean.push_back(low);
    }
    return clean;
}

CommandQueryParseResult SystemCommandCatalog::parseCommandQuery(std::string_view rawQuery) {
    const std::string_view trimmed = trimView(rawQuery);
    if (const size_t cmdLen = text_match::matchColonPrefixLength(trimmed, "cmd"); cmdLen > 0) {
        return {true, std::string(trimView(trimmed.substr(cmdLen)))};
    }
    return {false, std::string(trimmed)};
}

bool SystemCommandCatalog::shouldMixLauncherInGeneralQuery(std::string_view rawQuery) noexcept {
    const std::string_view trimmed = trimView(rawQuery);
    if (trimmed.size() < 2) return false;
    if (trimmed.find('\\') != std::string_view::npos || trimmed.find('/') != std::string_view::npos) {
        return false;
    }
    if (trimmed.find('*') != std::string_view::npos || trimmed.find('?') != std::string_view::npos) {
        return false;
    }
    if (trimmed.size() >= 2 && std::isalpha(static_cast<unsigned char>(trimmed[0])) && trimmed[1] == ':') {
        return false;
    }

    static constexpr std::array<std::string_view, 25> kDisqualifyingOps = {
        "content:", "c:", "ext:", "path:", "parent:", "p:", "file:", "folder:", "dir:",
        "size:", "dm:", "date:", "modified:", "regex:", "r:", "case:", "cs:", "exact:",
        "bm:", "app:", "flow:", "cmd:", "dl:", "ghd:", "download:"
    };
    const std::string low = toLowerAscii(trimmed);
    if (low.find("\xE5\x86\x85\xE5\xAE\xB9:") != std::string::npos) return false;
    for (const auto& op : kDisqualifyingOps) {
        const size_t pos = low.find(op);
        if (pos != std::string::npos && (pos == 0 || std::isspace(static_cast<unsigned char>(low[pos - 1])))) {
            return false;
        }
    }
    return true;
}

std::vector<SystemCommandMatch> SystemCommandCatalog::searchCommands(
    std::string_view query,
    size_t limit,
    bool allowEmptyQuery) {
    std::vector<SystemCommandMatch> hits;
    const std::string_view trimmed = trimView(query);
    if (trimmed.empty() && !allowEmptyQuery) return hits;

    const auto terms = splitLowerTokens(trimmed);
    const std::string fullQueryLower = toLowerAscii(trimmed);
    const size_t cap = limit == 0 ? kBuiltinCommands.size() : (std::min)(limit, kBuiltinCommands.size());

    hits.reserve(kBuiltinCommands.size());
    for (size_t idx = 0; idx < kBuiltinCommands.size(); ++idx) {
        const auto& cmd = kBuiltinCommands[idx];
        if (terms.empty()) {
            hits.push_back({&cmd, 500 - static_cast<int>(idx), false});
            continue;
        }

        const std::string idLower = toLowerAscii(cmd.id);
        const std::string titleEnLower = toLowerAscii(cmd.defaultTitleEn);
        const std::string titleZhLower = toLowerAscii(cmd.defaultTitleZh);
        const std::string hintLower = toLowerAscii(cmd.commandHint);
        const auto aliasTokens = splitLowerTokens(cmd.aliases);

        bool allMatched = true;
        int totalScore = 0;
        bool isExactAlias = false;

        if (terms.size() == 1) {
            const auto& term = terms[0];
            if (term == idLower) {
                isExactAlias = true;
            } else {
                for (const auto& a : aliasTokens) {
                    if (a == term) {
                        isExactAlias = true;
                        break;
                    }
                }
            }
            if (!isExactAlias && (fullQueryLower == titleEnLower || fullQueryLower == titleZhLower)) {
                isExactAlias = true;
            }
        } else if (fullQueryLower == titleEnLower || fullQueryLower == titleZhLower) {
            isExactAlias = true;
        }

        for (const auto& term : terms) {
            int termScore = 0;
            if (idLower == term) {
                termScore = 1000;
            } else {
                for (const auto& alias : aliasTokens) {
                    if (alias == term) {
                        termScore = (std::max)(termScore, 960);
                    } else if (alias.starts_with(term)) {
                        termScore = (std::max)(termScore, 800);
                    } else if (alias.find(term) != std::string::npos) {
                        termScore = (std::max)(termScore, 640);
                    }
                }
            }
            if (idLower.starts_with(term)) {
                termScore = (std::max)(termScore, 860);
            } else if (idLower.find(term) != std::string::npos) {
                termScore = (std::max)(termScore, 700);
            }
            if (titleZhLower == term || titleEnLower == term) {
                termScore = (std::max)(termScore, 950);
            } else if (titleZhLower.starts_with(term) || titleEnLower.starts_with(term)) {
                termScore = (std::max)(termScore, 760);
            } else if (titleZhLower.find(term) != std::string::npos ||
                       titleEnLower.find(term) != std::string::npos ||
                       hintLower.find(term) != std::string::npos) {
                termScore = (std::max)(termScore, 620);
            }

            if (termScore == 0) {
                allMatched = false;
                break;
            }
            totalScore += termScore;
        }

        if (allMatched) {
            if (isExactAlias) totalScore += 120;
            hits.push_back({&cmd, totalScore, isExactAlias});
        }
    }

    std::stable_sort(hits.begin(), hits.end(), [](const SystemCommandMatch& a, const SystemCommandMatch& b) {
        if (a.isExactAlias != b.isExactAlias) return a.isExactAlias > b.isExactAlias;
        if (a.score != b.score) return a.score > b.score;
        return std::string_view(a.spec->id) < std::string_view(b.spec->id);
    });

    if (hits.size() > cap) {
        hits.resize(cap);
    }
    return hits;
}

nlohmann::json SystemCommandCatalog::searchCommandsToJson(
    std::string_view query,
    size_t limit,
    bool allowEmptyQuery,
    bool preferChinese) {
    const auto matches = searchCommands(query, limit, allowEmptyQuery);
    nlohmann::json arr = nlohmann::json::array();
    for (const auto& m : matches) {
        const auto& cmd = *m.spec;
        const int matchRank = m.isExactAlias ? 0 : (m.score >= 760 ? 1 : 4);
        arr.push_back({
            {"name", preferChinese ? cmd.defaultTitleZh : cmd.defaultTitleEn},
            {"titleKey", cmd.titleKey},
            {"path", std::string("cmd://") + cmd.id},
            {"commandId", cmd.id},
            {"commandHint", cmd.commandHint},
            {"iconHint", cmd.iconHint},
            {"isDirectory", false},
            {"resultType", "command"},
            {"exactAliasMatch", m.isExactAlias},
            {"launcherScore", m.score},
            {"matchRank", matchRank},
            {"runCount", 0},
            {"frecencyScore", 0.0}
        });
    }
    return arr;
}

bool SystemCommandCatalog::executeWhitelistedCommand(std::string_view commandId, bool asAdmin) noexcept {
    const SystemCommandSpec* spec = findById(commandId);
    if (!spec) return false;

    // 安全系统动作（静音/音量/锁屏/显示桌面/保持唤醒）不经过 ShellExecute，
    // 且没有任何关机、重启、睡眠、注销等破坏性动作。
    if (spec->execFile == nullptr) {
        return executeSafeSystemAction(spec->id);
    }

    const wchar_t* verb = (asAdmin && spec->supportsRunAs) ? L"runas" : nullptr;

    if (spec->isHostsEditor) {
        wchar_t sysDir[MAX_PATH]{};
        const UINT len = GetSystemDirectoryW(sysDir, MAX_PATH);
        if (len == 0 || len >= MAX_PATH) return false;
        std::wstring hostsPath(sysDir, len);
        hostsPath += L"\\drivers\\etc\\hosts";
        return launchShellExecute(verb, L"notepad.exe", hostsPath.c_str());
    }

    if (launchShellExecute(verb, spec->execFile, spec->execParams)) {
        return true;
    }
    if (verb != nullptr && launchShellExecute(nullptr, spec->execFile, spec->execParams)) {
        return true;
    }
    if (spec->fallbackExecFile != nullptr) {
        return launchShellExecute(verb, spec->fallbackExecFile, nullptr) ||
               (verb != nullptr && launchShellExecute(nullptr, spec->fallbackExecFile, nullptr));
    }
    return false;
}

std::wstring SystemCommandCatalog::resolveNativeIconPath(std::string_view commandId) {
    const SystemCommandSpec* spec = findById(commandId);
    // 安全系统动作（execFile == nullptr）与 ms-settings:/shell: 一律回退到矢量图标
    if (!spec || !spec->execFile) return {};

    std::wstring candidate(spec->execFile);
    if (_wcsnicmp(candidate.c_str(), L"ms-settings:", 12) == 0 ||
        _wcsnicmp(candidate.c_str(), L"shell:", 6) == 0) {
        return {};
    }
    if (spec->isHostsEditor) {
        candidate = L"notepad.exe";
    } else if (commandId == "certmgr") {
        candidate = L"certmgr.dll";
    } else if (_wcsicmp(candidate.c_str(), L"rundll32.exe") == 0 && spec->execParams) {
        // 提取 rundll32 目标模块（如 sysdm.cpl,EditEnvironmentVariables -> sysdm.cpl）以呈现原生图标
        std::wstring_view paramsView(spec->execParams);
        const size_t cut = paramsView.find_first_of(L", \t");
        if (cut != std::wstring_view::npos && cut > 0) {
            candidate.assign(paramsView.substr(0, cut));
        }
    }

    auto tryResolve = [](const std::wstring& fileName) -> std::wstring {
        if (fileName.empty()) return {};
        if (GetFileAttributesW(fileName.c_str()) != INVALID_FILE_ATTRIBUTES) {
            return fileName;
        }
        wchar_t resolved[MAX_PATH * 2]{};
        const DWORD len = SearchPathW(nullptr, fileName.c_str(), nullptr,
                                      static_cast<DWORD>(std::size(resolved)), resolved, nullptr);
        if (len > 0 && len < std::size(resolved)) {
            return std::wstring(resolved, len);
        }
        return {};
    };

    if (std::wstring found = tryResolve(candidate); !found.empty()) {
        return found;
    }
    if (spec->fallbackExecFile) {
        return tryResolve(spec->fallbackExecFile);
    }
    return {};
}

}  // namespace tools3000::search
