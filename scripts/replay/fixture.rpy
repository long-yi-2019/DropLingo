label main_menu:
    call screen main_menu
    return
screen main_menu():
    textbutton "新游戏" text_font "DejaVuSans.ttf" action Start()
screen say(who, what):
    text what id "what" font "cn.otf"
screen input(prompt):
    vbox:
        text prompt font "cn.otf"
        input id "input"
    # If the virtual pointer is over a quick-menu action, Return can trigger
    # that action instead of submitting the name.
    textbutton "保存" area (150, 150, 200, 100) action Return("wrong-button")
label start:
    show text "An untranslated introduction."
    pause
    hide text
    $ renpy.test.testmouse.mouse_pos = (200, 200)
    $ visitor = renpy.input("输入姓名")
    $ pointer_x, pointer_y = renpy.test.testmouse.mouse_pos
    if visitor != "Zed" or (150 <= pointer_x < 350 and 150 <= pointer_y < 250):
        return
    "{i}大家好！{/i}"
    "再会。"
    return
translate None style default:
    font "cn.otf"

