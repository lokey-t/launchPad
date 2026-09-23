# LaunchPad v0.99

## 中文

- 新增全局搜索：内置本地文件索引，无需安装 Everything；优先索引和展示已添加内容与用户常用目录，系统文件靠后。
- 已添加应用以主题图标展示，支持部分名称、字符缩写和轻微拼写误差；点击直接启动。
- 电脑文件结果使用系统图标，显示路径、修改时间及大小，点击定位文件。支持回车进入结果、方向键选择、再次回车执行。
- 优化全局动画节奏：快速为基准的 0.7 倍、均衡为 1.0 倍、顺滑为 1.5 倍，并调整相应缓动。
- 优化窗口与玻璃背景关闭同步、图标悬停缩放及文件夹收起过渡，改善开机后快速显示和隐藏界面的稳定性。
- 整理程序目录：一级目录保留启动程序，依赖文件归入 runtime 子目录。

首次搜索会在后台建立索引并逐步补充结果；无权访问的目录会跳过。索引速度取决于文件数量和磁盘性能，不等同于 Everything 的 NTFS 索引速度。

提供 NSIS 单 EXE 离线安装包、便携完整版、需 .NET 8 Desktop Runtime 的精简包，以及从 v0.98.1 升级的合并增量 ZIP。更新保留用户配置与备份。插件开发教程与开发 skill 继续随源码提供；本地专用示例插件不包含在本次发布中。

## English

- Added global search with a built-in local file index; Everything is not required. Added content and common user folders are indexed and ranked before system files.
- Added apps appear as themed icon cards, support partial names, ordered abbreviations and minor typos, and launch on click.
- Computer results use Windows file icons and show paths, modified dates and sizes. Click to reveal a file. Press Enter to select results, use arrow keys to navigate, and press Enter again to act.
- Refined global motion timing: Fast uses 0.7×, Balanced 1.0× and Smooth 1.5× baseline durations, with corresponding easing.
- Improved coordinated window/glass dismissal, icon hover scaling, folder closing transitions and rapid show/hide stability after login.
- Simplified the application directory: the launcher remains at the top level and dependencies live in runtime/.

The first search builds an index in the background and adds results progressively. Inaccessible folders are skipped. Indexing speed depends on file count and disk performance; this is not equivalent to Everything's NTFS indexing.

Includes an offline NSIS setup EXE, a full portable ZIP, a smaller ZIP requiring .NET 8 Desktop Runtime, and bundled delta ZIPs from v0.98.1. Updates preserve settings and backups. Plugin documentation and the development skill remain in the source; local-only example plugins are excluded from this release.
