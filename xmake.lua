add_rules("mode.debug", "mode.release")

target("JiujianIME")
    set_kind("binary")
    add_includedirs("JiujianEngine")
    add_includedirs("JiujianService")
    add_files("JiujianProgram/*.cc")

target("JiujianService")
    set_kind("binary")
    add_files("JiujianService/*.cc")

target("JiujianEngine")
    set_kind("shared")
    add_files("JiujianEngine/*.cc")
