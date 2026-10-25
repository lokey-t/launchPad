# LaunchPad v1.0

## 中文

- 关闭或隐藏窗口后自动清空搜索，再次打开显示首页；双击同一文件或应用搜索结果只执行一次。
- 新增键盘、键盘模式遥控器与 XInput 手柄方向导航，覆盖主页、分类、文件夹、搜索及常规设置控件。
- 优化大量条目的虚拟化显示、异步图标加载与缓存、连续搜索候选复用，减少后台扫描和插件栏重复刷新。
- 配置修改合并后在后台串行保存，退出与恢复时保留最新数据；自动备份减少重复读取资源。
- 完善快捷方式导入、图标解析和备份恢复，新增当前管理员账户的管理员权限开机自启选项。
- 改善文件夹拖拽与过渡、窗口显隐、磨砂材质同步及主题切换。

提供单 EXE 离线安装包、便携完整版、需 .NET 8 Desktop Runtime（x64）的精简包，以及从 v0.99 升级的合并增量包。更新保留用户配置与备份。本地专用示例插件不包含在本次发布中。

文件搜索首次使用时在后台建立索引，无权访问的目录会跳过。手柄需支持 XInput；遥控器需发送键盘键码。性能取决于文件数量、硬件及系统调度。

## English

- Search clears when the window closes or hides, returning to the home view on reopening. Double-clicking the same file or app result performs its action once.
- Added directional navigation for keyboards, keyboard-mode remotes and XInput controllers across the home view, categories, folders, search and standard settings controls.
- Improved large lists with virtualization, asynchronous icon loading and caching, search candidate reuse, reduced background scanning and fewer plugin dock rebuilds.
- Coalesced configuration changes into serialized background saves while preserving the latest data during exit and restore. Automatic backups avoid redundant resource reads.
- Improved shortcut import, icon resolution and backup restore; added elevated startup for administrator accounts.
- Refined folder dragging and transitions, window visibility, frosted material synchronization and theme switching.

Includes an offline setup EXE, a full portable ZIP, a smaller ZIP requiring .NET 8 Desktop Runtime (x64), and bundled deltas from v0.99. Updates preserve settings and backups. Local-only example plugins are excluded.

File search builds its index in the background on first use and skips inaccessible directories. Controllers require XInput; remotes must send keyboard key codes. Performance depends on file count, hardware and system scheduling.
