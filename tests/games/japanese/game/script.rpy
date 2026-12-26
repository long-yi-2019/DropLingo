init python:
    config.searchpath.append(config.renpy_base + "/sdk-fonts")

translate None style default:
    font "SourceHanSansLite.ttf"

define a = Character(_("葵"))
define b = Character("蓮")
default guest = "Haru"
default tickets = 1
default route = "none"

label start:
    scene black
    "夕暮れの駅に着いた。"
    a "おかえり、[guest]！"
    b "{b}夜行列車{/b}が来たよ。"
    a "切符はあと [tickets] 枚。\n乗る？"
    menu:
        "列車に乗る" if tickets >= 1:
            $ route = "train"
            $ tickets -= 1
            jump train
        "駅で待つ":
            $ route = "station"
            jump station

label train:
    b "次は海辺の町だよ。"
    return

label station:
    a "ここで一緒に待とう。"
    return
