# Installed only in a temporary game copy, outside the CLI scan.
define config.gl_enable = False

label main_menu:
    call screen main_menu
    return

screen main_menu():
    textbutton "Start" action Start()

screen say(who, what):
    vbox:
        align (0.5, 0.8)
        if who is not None:
            text who id "who"
        text what id "what"

screen choice(items):
    vbox:
        align (0.5, 0.5)
        for index, item in enumerate(items):
            textbutton item.caption action item.action id ("option%d" % index)

init python:
    # Ren'Py advances test actions on rendered frames. Its software renderer
    # normally pauses redraws on static screens.
    config.needs_redraw_callbacks.append(lambda: True)
    import json
    import os
    expected = json.loads(os.environ["SDK_EXPECTED"])

    def check_text(widget, wanted):
        actual = "".join(widget.text) if widget else None
        if actual != wanted:
            raise AssertionError("Expected %r, displayed %r" % (wanted, actual))
        if widget is None:
            return
        # A missing font may still leave the expected string in the widget.
        for paragraph in widget.get_layout().paragraph_glyphs:
            for glyph in paragraph:
                if glyph.character >= 0x3000 and glyph.glyph == 0:
                    raise AssertionError("Missing glyph %r in %s" % (chr(glyph.character), widget.style.font))

    def check_line(speaker, line):
        check_text(renpy.get_displayable("say", "who"), speaker)
        check_text(renpy.get_displayable("say", "what"), line)

    def check_ending(branch):
        check_line(expected["names"][1 - branch], expected["endings"][branch])
        actual = (route, getattr(store, expected["counter"]))
        wanted = (expected["routes"][branch], expected["counts"][branch])
        if actual != wanted:
            raise AssertionError("Expected route and counter %r, got %r" % (wanted, actual))

testsuite global:
    before testcase:
        $ _test.timeout = 3.0
        $ _test.transition_timeout = 0.05
        # Restored screens must exactly match the original screenshots.
        $ _test.screenshot_directory = "screenshots/" + ("original" if expected["stage"] == "restored" else expected["stage"])
        if not screen "main_menu":
            run MainMenu(confirm=False)

testcase play:
    parameter branch = [0, 1]
    if eval (expected["previous"] is not None):
        $ renpy.load("%s-%d" % (expected["previous"], branch))
        assert screen "say" timeout 2.0
        $ check_ending(branch)
        advance until screen "main_menu"
    click "Start"
    assert screen "say" timeout 2.0
    $ check_line(None, expected["intro"])
    assert eval (_preferences.language is None)
    advance
    $ check_line(expected["names"][0], expected["greeting"])
    advance
    $ check_line(expected["names"][1], expected["tagged"])
    screenshot "tagged"
    advance
    $ check_line(expected["names"][0], expected["question"])
    screenshot "question"
    advance until screen "choice"
    assert text (expected["choices"][0])
    assert text (expected["choices"][1])
    $ check_text(renpy.get_displayable("choice", "option0"), expected["choices"][0])
    $ check_text(renpy.get_displayable("choice", "option1"), expected["choices"][1])
    screenshot "choices"
    click text (expected["choices"][branch])
    assert screen "say" timeout 2.0
    $ check_ending(branch)
    screenshot ("ending-%d" % branch)
    $ renpy.save("%s-%d" % (expected["stage"], branch), include_screenshot=False)
    advance until screen "main_menu"
    $ renpy.load("%s-%d" % (expected["stage"], branch))
    assert screen "say" timeout 2.0
    $ check_ending(branch)
    advance until screen "main_menu"
