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
