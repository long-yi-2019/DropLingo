define a = Character(_("Alice"))
define b = Character("Bob")
default guest = "Alex"
default mana = 10
default route = "none"

label start:
    scene black
    "It was a beautiful morning."
    a "Good morning, [guest]!"
    b "{i}Silver Moon Academy{/i} is open."
    a "You have [mana] Mana.\nReady?"
    menu:
        "Go to the academy" if mana >= 10:
            $ route = "academy"
            $ mana -= 10
            jump academy
        "Stay here":
            $ route = "home"
            jump home

label academy:
    b "Welcome to Silver Moon Academy."
    return

label home:
    a "See you tomorrow."
    return
