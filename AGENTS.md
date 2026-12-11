# 项目信息
名称：九键输入法 （JiujianIME）
开发语言：Rust stable
目标平台：Windows 11
架构：AMD64，ARM64

# 模块规划
Base：公共函数库，公共依赖
Config：配置程序
Service：后台服务程序
Daemon：运行实例，响应键盘输入
Engine：九键输入引擎

# 编译
1. 在项目根目录下创建build目录。
2. 对于DEBUG编译，在build目录中创建debug目录，所有编译内容保存到debug目录中。
3. 对于RELEASE编译，在build目录中创建release目录，所有编译内容保存到release目录中。
4. 每次编译时同时进行DEBUG编译、RELEASE编译。
5. 将RELEASE编译出的文件打包进同一个安装程序（同时生成`JiujianIME_{VERSION}_{ARCHITECTURE}_installer.msi` 和 `JiujianIME_{VERSION}_{ARCHITECTURE}_installer.exe`），安装程序保存到build目录中。
6. 每个模块都编译为独立的二进制文件。

# 核心创意
利用键盘的独立数字小键盘实现原手机的T9键盘，主要实现汉语拼音输入法。由于键盘的独立数字小键盘的数字排布与手机T9键盘不同，因此允许用户自行调整。
所有的配置都保存到单独的sqlite数据库中，该数据库命名为：jiujianime.t9.chinese.config.db。
该输入法仅响应独立数字小键盘的输入，如果用户使用键盘的字母按键进行输入，则调用用户设置的第一个汉语拼音输入法，此条目也允许用户进行调整。

# Rust Project
项目名为 JiujianIME。

# 属性信息
设定存在于根目录下的PROPERTY.md中，每次编译前需检查该文件是否存在更新内容。
