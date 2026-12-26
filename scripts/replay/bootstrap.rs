// Launch the SDK interpreter through its standard embedding API, inside the
// restricted child only. This helper never starts a game outside AppContainer.
use std::{ffi::c_void, os::windows::ffi::OsStrExt, ptr::null_mut};
#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryW(path: *const u16) -> *mut c_void;
    fn GetProcAddress(h: *mut c_void, n: *const u8) -> *mut c_void;
    fn GetCurrentProcess() -> *mut c_void;
}
#[link(name = "advapi32")]
extern "system" {
    fn OpenProcessToken(p: *mut c_void, access: u32, t: *mut *mut c_void) -> i32;
    fn GetTokenInformation(
        h: *mut c_void,
        class: u32,
        info: *mut c_void,
        size: u32,
        ret: *mut u32,
    ) -> i32;
}
fn main() {
    unsafe {
        let mut tok = null_mut();
        assert_ne!(OpenProcessToken(GetCurrentProcess(), 8, &mut tok), 0);
        for (c, v) in [(29u32, 1u32), (30, 0)] {
            let mut buf = [0u32; 2048];
            let mut n = 0;
            assert_ne!(
                GetTokenInformation(tok, c, buf.as_mut_ptr().cast(), 8192, &mut n),
                0
            );
            assert_eq!(buf[0], v);
        }
        let exe = std::env::current_exe().unwrap();
        let path = exe.parent().unwrap().join("libpython3.12.dll");
        let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let lib = LoadLibraryW(name.as_ptr());
        assert!(!lib.is_null(), "{:?}", std::io::Error::last_os_error());
        let renpydll = exe.parent().unwrap().join("librenpython.dll");
        let n: Vec<u16> = renpydll.as_os_str().encode_wide().chain([0]).collect();
        let renpy = LoadLibraryW(n.as_ptr());
        assert!(!renpy.is_null(), "{:?}", std::io::Error::last_os_error());
        let append = GetProcAddress(lib, b"PyImport_AppendInittab\0".as_ptr());
        assert!(!append.is_null());
        let init: unsafe extern "C" fn(*const u8, *mut c_void) -> i32 = std::mem::transmute(append);
        for (name, symbol) in [
            ("_brotli\0", "PyInit__brotli\0"),
            ("_renpy\0", "PyInit__renpy\0"),
            ("renpy.astsupport\0", "PyInit_renpy_astsupport\0"),
            ("renpy.audio.filter\0", "PyInit_renpy_audio_filter\0"),
            (
                "renpy.audio.renpysound\0",
                "PyInit_renpy_audio_renpysound\0",
            ),
            ("renpy.cslots\0", "PyInit_renpy_cslots\0"),
            (
                "renpy.display.accelerator\0",
                "PyInit_renpy_display_accelerator\0",
            ),
            ("renpy.display.matrix\0", "PyInit_renpy_display_matrix\0"),
            (
                "renpy.display.quaternion\0",
                "PyInit_renpy_display_quaternion\0",
            ),
            ("renpy.display.render\0", "PyInit_renpy_display_render\0"),
            ("renpy.encryption\0", "PyInit_renpy_encryption\0"),
            ("renpy.gl2.assimp\0", "PyInit_renpy_gl2_assimp\0"),
            ("renpy.gl2.gl2draw\0", "PyInit_renpy_gl2_gl2draw\0"),
            ("renpy.gl2.gl2mesh\0", "PyInit_renpy_gl2_gl2mesh\0"),
            ("renpy.gl2.gl2mesh2\0", "PyInit_renpy_gl2_gl2mesh2\0"),
            ("renpy.gl2.gl2mesh3\0", "PyInit_renpy_gl2_gl2mesh3\0"),
            ("renpy.gl2.gl2model\0", "PyInit_renpy_gl2_gl2model\0"),
            ("renpy.gl2.gl2physics\0", "PyInit_renpy_gl2_gl2physics\0"),
            ("renpy.gl2.gl2polygon\0", "PyInit_renpy_gl2_gl2polygon\0"),
            ("renpy.gl2.gl2shader\0", "PyInit_renpy_gl2_gl2shader\0"),
            (
                "renpy.gl2.gl2statecache\0",
                "PyInit_renpy_gl2_gl2statecache\0",
            ),
            ("renpy.gl2.gl2texture\0", "PyInit_renpy_gl2_gl2texture\0"),
            ("renpy.gl2.gl2uniform\0", "PyInit_renpy_gl2_gl2uniform\0"),
            ("renpy.gl2.live2dmodel\0", "PyInit_renpy_gl2_live2dmodel\0"),
            ("renpy.lexersupport\0", "PyInit_renpy_lexersupport\0"),
            ("renpy.pydict\0", "PyInit_renpy_pydict\0"),
            ("renpy.pygame.color\0", "PyInit_renpy_pygame_color\0"),
            (
                "renpy.pygame.controller\0",
                "PyInit_renpy_pygame_controller\0",
            ),
            ("renpy.pygame.display\0", "PyInit_renpy_pygame_display\0"),
            ("renpy.pygame.draw\0", "PyInit_renpy_pygame_draw\0"),
            ("renpy.pygame.error\0", "PyInit_renpy_pygame_error\0"),
            ("renpy.pygame.event\0", "PyInit_renpy_pygame_event\0"),
            ("renpy.pygame.gfxdraw\0", "PyInit_renpy_pygame_gfxdraw\0"),
            ("renpy.pygame.image\0", "PyInit_renpy_pygame_image\0"),
            ("renpy.pygame.iostream\0", "PyInit_renpy_pygame_iostream\0"),
            ("renpy.pygame.joystick\0", "PyInit_renpy_pygame_joystick\0"),
            ("renpy.pygame.key\0", "PyInit_renpy_pygame_key\0"),
            ("renpy.pygame.locals\0", "PyInit_renpy_pygame_locals\0"),
            ("renpy.pygame.mouse\0", "PyInit_renpy_pygame_mouse\0"),
            ("renpy.pygame.power\0", "PyInit_renpy_pygame_power\0"),
            ("renpy.pygame.rect\0", "PyInit_renpy_pygame_rect\0"),
            ("renpy.pygame.scrap\0", "PyInit_renpy_pygame_scrap\0"),
            ("renpy.pygame.surface\0", "PyInit_renpy_pygame_surface\0"),
            ("renpy.pygame.time\0", "PyInit_renpy_pygame_time\0"),
            (
                "renpy.pygame.transform\0",
                "PyInit_renpy_pygame_transform\0",
            ),
            ("renpy.style\0", "PyInit_renpy_style\0"),
            (
                "renpy.styledata.style_activate_functions\0",
                "PyInit_renpy_styledata_style_activate_functions\0",
            ),
            (
                "renpy.styledata.style_functions\0",
                "PyInit_renpy_styledata_style_functions\0",
            ),
            (
                "renpy.styledata.style_hover_functions\0",
                "PyInit_renpy_styledata_style_hover_functions\0",
            ),
            (
                "renpy.styledata.style_idle_functions\0",
                "PyInit_renpy_styledata_style_idle_functions\0",
            ),
            (
                "renpy.styledata.style_insensitive_functions\0",
                "PyInit_renpy_styledata_style_insensitive_functions\0",
            ),
            (
                "renpy.styledata.style_selected_activate_functions\0",
                "PyInit_renpy_styledata_style_selected_activate_functions\0",
            ),
            (
                "renpy.styledata.style_selected_functions\0",
                "PyInit_renpy_styledata_style_selected_functions\0",
            ),
            (
                "renpy.styledata.style_selected_hover_functions\0",
                "PyInit_renpy_styledata_style_selected_hover_functions\0",
            ),
            (
                "renpy.styledata.style_selected_idle_functions\0",
                "PyInit_renpy_styledata_style_selected_idle_functions\0",
            ),
            (
                "renpy.styledata.style_selected_insensitive_functions\0",
                "PyInit_renpy_styledata_style_selected_insensitive_functions\0",
            ),
            (
                "renpy.styledata.styleclass\0",
                "PyInit_renpy_styledata_styleclass\0",
            ),
            ("renpy.text.bidi\0", "PyInit_renpy_text_bidi\0"),
            ("renpy.text.ftfont\0", "PyInit_renpy_text_ftfont\0"),
            ("renpy.text.hbfont\0", "PyInit_renpy_text_hbfont\0"),
            (
                "renpy.text.textsupport\0",
                "PyInit_renpy_text_textsupport\0",
            ),
            ("renpy.text.texwrap\0", "PyInit_renpy_text_texwrap\0"),
            ("renpy.tfd\0", "PyInit_renpy_tfd\0"),
            ("renpy.uguu.gl\0", "PyInit_renpy_uguu_gl\0"),
            ("renpy.uguu.uguu\0", "PyInit_renpy_uguu_uguu\0"),
        ] {
            let addr = GetProcAddress(renpy, symbol.as_ptr());
            assert!(!addr.is_null());
            assert_eq!(init(name.as_ptr(), addr), 0);
        }
        let proc = GetProcAddress(lib, b"Py_Main\0".as_ptr());
        assert!(!proc.is_null());
        let pymain: unsafe extern "C" fn(i32, *mut *mut u16) -> i32 = std::mem::transmute(proc);
        let mut args: Vec<Vec<u16>> = std::env::args_os()
            .map(|v| v.encode_wide().chain([0]).collect())
            .collect();
        args[0] = exe.as_os_str().encode_wide().chain([0]).collect();
        let mut pointers: Vec<*mut u16> = args.iter_mut().map(|v| v.as_mut_ptr()).collect();
        std::process::exit(pymain(pointers.len() as i32, pointers.as_mut_ptr()));
    }
}
