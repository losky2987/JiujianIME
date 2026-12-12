# 模块信息
模块名：base (内部名：JiujianIME.Base)。
用途：公共函数库。

# 编译参考
目标：Windows 11。
架构及命名：AMD64: JiujianIME.Base.AMD64.dll；ARM64: JiujianIME.Base.ARM64.dll。
属性信息：PROPERTY->base。

# 功能设计
ConfigDB：此子模块用于实现sqlite的读写，可调用第三方库。
WindowsCall：此子模块包含所有所需的Windows API，并进行适当包装以重复使用。
UIRenderer：利用Vulkan API渲染用户界面的渲染器，具有抗锯齿和垂直同步能力，字体渲染如有可能调用系统实现，如果系统实现无法直接调用，则利用FreeType协助实现。
UICompose：类Vue3的用户界面组件，样式，动画。同时增加常用UI控件的具体实现和接口。
