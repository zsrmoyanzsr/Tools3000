---
version: alpha
name: Tools3000-native
description: Native Win32 clipboard, launcher, and settings. Dark-only command-palette chrome adapted from Raycast DESIGN.md, with Apple grouped-card settings and a single quiet accent.
sources:
  - design-ref/raycast-DESIGN.md
  - design-ref/apple-DESIGN.md
  - design-ref/linear-DESIGN.md
---

# Tools3000 DESIGN.md

本文件把网上取回的 DESIGN.md 落到本仓库的原生窗口。剪贴板和启动器按 Raycast 命令面板来画；设置页按 Apple 深色分组卡片来画。不引入 WebView，不改 440 宽剪贴板，不把预览窗盖到列表上。

## Overview

界面是一块抬亮后的深灰画布，不再用近黑。层次靠表面色阶和轻发丝边。快捷键用键帽。选中行比周围亮一档，但不铺饱和蓝。

参考来源：

- Raycast DESIGN.md：canvas `#07080a`，surface `#0d0d0d`，elevated `#101111`，card `#121212`，hairline `#242728`，命令面板选中行、键帽、搜索条。
- Apple DESIGN.md：深色砖 `#272729`，分组卡片，单一交互蓝只用于真正的操作，不铺满选中行。
- Linear DESIGN.md：近黑画布和发丝边，强调色只出现在焦点和少数操作上。

## Colors

- canvas: `#242428`
- surface: `#2c2c30`
- surface-elevated: `#3a3a40`
- surface-card: `#404048`
- apple-tile: `#323238`
- hairline: `#4e4e56`
- ink: `#f5f5f7`
- body: `#f5f5f7`
- mute: `#aeaeb4`
- primary-cta: `#ffffff`
- on-primary: `#000000`
- accent-blue: `#57c1ff`（只用于焦点或说明，不铺选中行）
- danger: `#ff6161`

## Typography

继续用 HarmonyOS Sans SC，灰阶 DirectWrite。

- 窗口标题 17 / 半粗
- 列表主文 15 / 半粗
- 列表副文 12 / 常规，mute
- 键帽 11 / 半粗
- 设置正文 15 / 常规

## Components

- 搜索条：`surface-elevated`，1px `hairline`，圆角 8px，高约 36px。
- 分段标签：默认透明；选中为 `surface-elevated` 胶囊，文字 `ink`。
- 命令行默认透明；悬停 `surface-card`；选中 `surface-card`，圆角 6px。
- 键帽：`surface-card`，圆角 4–6px，高约 20px。
- 设置卡片：`apple-tile` 或 `surface-card`，圆角 10–12px，行间发丝线。
- 设置侧栏选中：`surface-elevated`，文字 `ink`。

## Do's and Don'ts

- 保持深色，但画布用深灰，不用近黑。
- 层次用表面色阶，不用投影。
- 选中行不要铺饱和蓝。
- 饱和强调色不要铺到按钮和选中铬件上。
- 保持 440 宽剪贴板和外侧预览。
