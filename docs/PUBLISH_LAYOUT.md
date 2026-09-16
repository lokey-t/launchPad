# 成品目录 / Published application layout

普通 `dotnet publish`（非单文件模式）及发行构建默认生成：

```text
LaunchPad.exe
runtime/
    LaunchPad.dll
    LaunchPad.deps.json
    LaunchPad.runtimeconfig.json
    ...运行依赖和语言资源 / dependencies and language resources
```

根目录的 EXE 由 .NET SDK 的 CreateAppHost 生成，直接加载 `runtime/LaunchPad.dll`，没有额外启动进程，也不会在启动时解压依赖。完整版的 .NET 运行库同样位于 runtime 内；精简版仍需安装对应的 .NET Desktop Runtime。

`dotnet build` 保留标准开发目录，以兼容调试和测试。旧布局诊断构建可使用 `-p:OrganizePublishLayout=false`，正式发行脚本使用默认的新布局。建议每次发布到新的空目录。

安装器与增量更新同时支持原有平铺布局及新布局。跨布局升级会将新依赖写入 runtime；原有安装目录的历史文件不会自动删除。用户配置、插件和备份的数据位置不变。移动或分发软件时需要携带整个文件夹，不能仅复制 EXE。

The root executable is an SDK-generated apphost loading `runtime/LaunchPad.dll` directly, without an extra launcher process or runtime extraction. Self-contained packages keep the CLR under runtime; framework-dependent packages still require .NET Desktop Runtime.

Development builds retain the standard layout. Publish to a fresh directory; use `-p:OrganizePublishLayout=false` only when explicitly testing the old layout. Installer and updater accept both layouts. Migration retains historical files in existing installations; it does not remove user data. Distribute the complete application directory, not only the executable.

验证包括 / Validation covers:
- 完整版和精简版启动入口、共享运行时插件 / Both apphosts and shared-runtime plugins.
- NSIS 隔离安装及全部文件校验 / Isolated NSIS installation and payload hashes.
- 旧布局迁移、新布局增量更新及完整 ZIP / Flat-to-nested migration, nested deltas and full ZIPs.
- 安装失败回滚及数据保留 / Installer rollback and data preservation.
