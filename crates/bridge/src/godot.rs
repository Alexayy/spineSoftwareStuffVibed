//! Small binding for a single static String -> String method. Uses Godot's
//! 4.2 GDExtension ABI. No Godot objects, variants or callbacks escape a call.
//! All API symbols are checked before registering the class.
use std::{
    ffi::{c_char, c_void},
    ptr::{from_mut, null_mut},
    sync::OnceLock,
};
type Ptr = *mut c_void;
type Getter = unsafe extern "C" fn(*const c_char) -> Option<unsafe extern "C" fn()>;
type Convert = unsafe extern "C" fn(Ptr, Ptr);
type Destroy = unsafe extern "C" fn(Ptr);
type Callback = unsafe extern "C" fn(Ptr, i32);
type Call = unsafe extern "C" fn(Ptr, Ptr, *const Ptr, i64, Ptr, *mut [i32; 3]);
const STRING: i32 = 4;
const STRING_NAME: i32 = 21;
const SCENE: i32 = 2;

// Layouts match GDExtensionInitialization, GDExtensionClassCreationInfo2,
// GDExtensionPropertyInfo and GDExtensionClassMethodInfo, respectively.
#[repr(C)]
pub struct Init {
    level: i32,
    userdata: Ptr,
    initialize: Callback,
    deinitialize: Callback,
}
#[repr(C)]
struct Class {
    is_virtual: u8,
    is_abstract: u8,
    exposed: u8,
    // No instance state. The abstract class registers static methods only.
    callbacks: [Ptr; 18],
    userdata: Ptr,
}
#[repr(C)]
struct Property {
    kind: i32,
    name: Ptr,
    class_name: Ptr,
    hint: u32,
    hint_string: Ptr,
    usage: u32,
}
#[repr(C)]
struct Method {
    name: Ptr,
    userdata: Ptr,
    call: Call,
    ptrcall: Ptr,
    flags: u32,
    returns: u8,
    result: *mut Property,
    result_metadata: i32,
    argc: u32,
    args: *mut Property,
    metadata: *mut i32,
    defaults: u32,
    values: Ptr,
}
// Checked against sizeof and offsetof from Godot's generated C header.
// These checks run on both native and cross-compiled desktop builds.
#[cfg(target_pointer_width = "64")]
const _: () = {
    use std::mem::{offset_of, size_of};
    assert!(size_of::<Init>() == 32);
    assert!(size_of::<Class>() == 160 && offset_of!(Class, userdata) == 152);
    assert!(size_of::<Property>() == 48 && offset_of!(Property, hint_string) == 32);
    assert!(size_of::<Method>() == 88);
    assert!(offset_of!(Method, call) == 16);
    assert!(offset_of!(Method, result) == 40);
    assert!(offset_of!(Method, args) == 56);
};

struct Api {
    register: unsafe extern "C" fn(Ptr, Ptr, Ptr, *const Class),
    method: unsafe extern "C" fn(Ptr, Ptr, *const Method),
    unregister: unsafe extern "C" fn(Ptr, Ptr),
    name: unsafe extern "C" fn(Ptr, *const c_char),
    read: unsafe extern "C" fn(Ptr, *mut u8, i64) -> i64,
    write: unsafe extern "C" fn(Ptr, *const u8, i64),
    kind: unsafe extern "C" fn(Ptr) -> i32,
    to_variant: Convert,
    from_variant: Convert,
    drop_name: Destroy,
    drop_string: Destroy,
}
static API: OnceLock<Api> = OnceLock::new();

// Both String and StringName use one pointer of opaque, pointer-aligned storage.
fn addr(x: &mut usize) -> Ptr {
    from_mut(x).cast()
}
unsafe extern "C" fn register(lib: Ptr, level: i32) {
    if level != SCENE {
        return;
    }
    let Some(api) = API.get() else {
        return;
    };
    let mut names = [0usize; 5];
    let [class, parent, method, arg, empty] = names.each_mut().map(addr);
    let mut hint = 0;
    unsafe {
        for (p, s) in [
            (class, c"LumaRuntime"),
            (parent, c"Object"),
            (method, c"request"),
            (arg, c"json"),
            (empty, c""),
        ] {
            (api.name)(p, s.as_ptr());
        }
        (api.write)(addr(&mut hint), c"".as_ptr().cast(), 0);
        (api.register)(
            lib,
            class,
            parent,
            &Class {
                is_virtual: 0,
                is_abstract: 1,
                exposed: 1,
                callbacks: [null_mut(); 18],
                userdata: null_mut(),
            },
        );
        let hint_string = addr(&mut hint);
        let prop = |name| Property {
            kind: STRING,
            name,
            class_name: empty,
            hint: 0,
            hint_string,
            usage: 6,
        };
        (api.method)(
            lib,
            class,
            &Method {
                name: method,
                userdata: null_mut(),
                call,
                ptrcall: null_mut(),
                // STATIC | VARARG | NORMAL forces the checked Variant call path.
                flags: 32 | 16 | 1,
                returns: 1,
                result: &mut prop(empty),
                result_metadata: 0,
                argc: 1,
                args: &mut prop(arg),
                metadata: &mut 0,
                defaults: 0,
                values: null_mut(),
            },
        );
        (api.drop_string)(addr(&mut hint));
        for n in &mut names {
            (api.drop_name)(addr(n));
        }
    }
}
unsafe extern "C" fn unregister(lib: Ptr, level: i32) {
    if level != SCENE {
        return;
    }
    let Some(api) = API.get() else {
        return;
    };
    let mut name = 0;
    unsafe {
        (api.name)(addr(&mut name), c"LumaRuntime".as_ptr());
        (api.unregister)(lib, addr(&mut name));
        (api.drop_name)(addr(&mut name));
    }
}
unsafe extern "C" fn call(
    _: Ptr,
    _: Ptr,
    args: *const Ptr,
    count: i64,
    out: Ptr,
    error: *mut [i32; 3],
) {
    let Some(api) = API.get() else {
        return;
    };
    unsafe {
        if error.is_null() {
            return;
        }
        if args.is_null() || out.is_null() || count != 1 {
            *error = [if count > 1 { 3 } else { 4 }, 0, 1];
            return;
        }
        if (*args).is_null() || (api.kind)(*args) != STRING {
            *error = [2, 0, STRING];
            return;
        }
        *error = [0; 3];
        let mut s = 0;
        (api.from_variant)(addr(&mut s), *args);
        let len = (api.read)(addr(&mut s), null_mut(), 0);
        let mut bytes = vec![0; len.clamp(0, super::MAX_REQUEST as i64 + 1) as usize];
        if len <= super::MAX_REQUEST as i64 && len > 0 {
            (api.read)(addr(&mut s), bytes.as_mut_ptr(), len);
        }
        (api.drop_string)(addr(&mut s));
        let reply = super::request(&bytes);
        (api.write)(addr(&mut s), reply.as_ptr(), reply.len() as i64);
        (api.to_variant)(out, addr(&mut s));
        (api.drop_string)(addr(&mut s));
    }
}

/// # Safety
/// Called only by Godot with the GDExtension initialization arguments.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn luma_godot_init(get: Getter, lib: Ptr, init: *mut Init) -> u8 {
    if lib.is_null() || init.is_null() {
        return 0;
    }
    macro_rules! load {
        ($name:expr,$ty:ty) => {{
            let Some(f) = get($name.as_ptr()) else {
                return 0;
            };
            std::mem::transmute::<unsafe extern "C" fn(), $ty>(f)
        }};
    }
    unsafe {
        let destructor = load!(
            c"variant_get_ptr_destructor",
            unsafe extern "C" fn(i32) -> Option<Destroy>
        );
        let Some(drop_name) = destructor(STRING_NAME) else {
            return 0;
        };
        let Some(drop_string) = destructor(STRING) else {
            return 0;
        };
        let Some(to_variant) = load!(
            c"get_variant_from_type_constructor",
            unsafe extern "C" fn(i32) -> Option<Convert>
        )(STRING) else {
            return 0;
        };
        let Some(from_variant) = load!(
            c"get_variant_to_type_constructor",
            unsafe extern "C" fn(i32) -> Option<Convert>
        )(STRING) else {
            return 0;
        };
        let api = Api {
            register: load!(
                c"classdb_register_extension_class2",
                unsafe extern "C" fn(Ptr, Ptr, Ptr, *const Class)
            ),
            method: load!(
                c"classdb_register_extension_class_method",
                unsafe extern "C" fn(Ptr, Ptr, *const Method)
            ),
            unregister: load!(
                c"classdb_unregister_extension_class",
                unsafe extern "C" fn(Ptr, Ptr)
            ),
            name: load!(
                c"string_name_new_with_utf8_chars",
                unsafe extern "C" fn(Ptr, *const c_char)
            ),
            read: load!(
                c"string_to_utf8_chars",
                unsafe extern "C" fn(Ptr, *mut u8, i64) -> i64
            ),
            write: load!(
                c"string_new_with_utf8_chars_and_len",
                unsafe extern "C" fn(Ptr, *const u8, i64)
            ),
            kind: load!(c"variant_get_type", unsafe extern "C" fn(Ptr) -> i32),
            to_variant,
            from_variant,
            drop_name,
            drop_string,
        };
        if API.set(api).is_err() {
            return 0;
        }
        *init = Init {
            level: SCENE,
            userdata: lib,
            initialize: register,
            deinitialize: unregister,
        };
    }
    1
}
