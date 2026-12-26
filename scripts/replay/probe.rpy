# Added only inside the disposable copy, before the SDK's test command.
define config.gl_enable = False
init 999 python:
    from renpy.display.core import Interface as _dl_interface
    from renpy.text.text import Text as _dl_text
    def _dl_no_capture(*args, **kwargs):
        return False
    _dl_interface.take_screenshot = _dl_no_capture
    _dl_interface.save_screenshot = _dl_no_capture
    config.has_autosave = False
    config.autosave_on_input = False
    config.autosave_on_choice = False
    config.tracesave_screenshot = False
    config.needs_redraw_callbacks.append(lambda: True)
    # We test the default-language slot. The preference is disposable.
    if renpy.has_screen("choose_language"):
        persistent.choose_language = True
    _dl_seen = set()
    _dl_playing = False
    _dl_count = 0
    _dl_t0 = 0.0
    _dl_failed = False

    def _dl_emit(value):
        import os
        os.write(1, ("\nDLP1 " + value + "\n").encode("utf8"))

    def _dl_han(n):
        return 0x3400 <= n <= 0x9fff or 0x20000 <= n <= 0x323af

    def _dl_probe(w):
        import json, re
        layout = w.get_layout()
        if layout is None:
            return
        text = "".join(i for i in w.text if isinstance(i, str))
        if not text.strip():
            return
        # Determine visibility from the active screen / displayed master text,
        # not just a successful lookup in Ren'Py's translation table.
        phase = "other"
        if renpy.get_screen("main_menu"):
            phase = "menu"
        elif renpy.get_screen("input"):
            phase = "input"
        elif renpy.get_screen("say") and renpy.get_displayable("say","what") is w:
            phase = "say"
        elif renpy.get_screen("choice"):
            phase = "choice"
        elif _dl_playing and renpy.showing("text"):
            phase = "caption"
        han = [g for line in layout.paragraph_glyphs for g in line if _dl_han(g.character)]
        missing = "".join(chr(g.character) for g in han if not g.glyph)
        tilted = False
        for p in layout.paragraphs:
            for ts, s in p:
                if isinstance(s,str) and any(_dl_han(ord(c)) for c in s) and hasattr(ts, "font"):
                    key = (ts.font, ts.bold, ts.italic)
                    # These are the effective flags passed to the font loader.
                    if config.font_replacement_map.get(key, key)[2]:
                        tilted = True
        key = (phase,text,missing,tilted)
        if key in _dl_seen or len(_dl_seen) >= 2048:
            return
        _dl_seen.add(key)
        plain = re.sub(r"\{[^{}]*\}|\[[^\[\]]*\]", "", text).strip()
        if not plain:
            return
        # Report a full string only. No raw traces, screenshots or scripts.
        candidate = None
        if len(text.encode("utf8")) <= 4096 and (re.search(r"[\u3041-\u30ff]{2,}",plain) or
            (not han and (re.search(r"[A-Za-z]{2,}[^a-zA-Z]+[A-Za-z]{2,}",plain) or
            plain.lower() in ("new","new game","start","load","save","quit","exit","help","options","settings","return","continue","preferences","about")))):
            candidate = text
        _dl_emit(json.dumps({"where":phase,"cjk":bool(han),"missing":missing[:2048],"italic":tilted,"candidate":candidate},ensure_ascii=False))

    _dl_base_render = _dl_text.render
    def _dl_render(self,width,height,st,at):
        global _dl_failed
        result = _dl_base_render(self,width,height,st,at)
        try:
            _dl_probe(self)
        except Exception:
            _dl_failed = True
        return result
    _dl_text.render = _dl_render

    def _dl_count_interaction():
        global _dl_count
        _dl_count += 1
    config.interact_callbacks.append(_dl_count_interaction)
    def _dl_reset():
        import time
        global _dl_t0, _dl_count
        _dl_t0 = time.monotonic()
        _dl_count = 0
    def _dl_input_position():
        # With no position, the test runner can pick a random quick-menu
        # button. Return would then activate it instead of accepting the name.
        boxes = [f for f in renpy.display.focus.focus_list if f.x is not None]
        for x, y in [(8, 8), (config.screen_width - 8, 8), (config.screen_width // 2, config.screen_height // 2)]:
            if not any(f.x <= x < f.x + f.w and f.y <= y < f.y + f.h for f in boxes):
                return (x, y)
        return (8, 8)
    def _dl_ready(extra=False):
        import time
        if renpy.get_screen("input") or renpy.get_screen("choice"):
            return True
        if not extra and renpy.get_screen("say"):
            return True
        if extra and renpy.get_screen("main_menu"):
            return True
        return _dl_count >= 28 or time.monotonic()-_dl_t0 >= 16.0

testcase droplingo_render_probe:
    only True
    $ _test.timeout = 23.0
    $ _test.transition_timeout = 0.1
    advance until eval (renpy.get_screen("main_menu") or renpy.get_screen("say") or renpy.get_screen("input") or renpy.get_screen("choice"))
    pause 0.4
    $ _dl_playing = True
    if screen "main_menu":
        $ _dl_reset()
        run Start()
        advance until eval (_dl_ready())
        pause 0.35
    if screen "input":
        $ _dl_position = _dl_input_position()
        move pos (_dl_position)
        pause 0.15
        type "Zed" pos (_dl_position)
        $ _dl_reset()
        keysym "K_RETURN" pos (_dl_position)
        pause 0.2
        advance until eval (_dl_ready())
        pause 0.35
    if screen "say":
        $ _dl_reset()
        advance until eval (_dl_ready(True))
        pause 0.25
    if eval (not _dl_failed and len(_dl_seen) < 2048):
        $ _dl_emit("end")

