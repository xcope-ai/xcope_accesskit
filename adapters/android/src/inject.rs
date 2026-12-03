// Copyright 2025 The AccessKit Authors. All rights reserved.
// Licensed under the Apache License, Version 2.0 (found in
// the LICENSE-APACHE file) or the MIT license (found in
// the LICENSE-MIT file), at your option.

// Derived from jni-rs
// Copyright 2016 Prevoty, Inc. and jni-rs contributors
// Licensed under the Apache License, Version 2.0 (found in
// the LICENSE-APACHE file) or the MIT license (found in
// the LICENSE-MIT file), at your option.

use accesskit::{ActionHandler, ActivationHandler, TreeUpdate};
use jni::{
    JNIEnv, JavaVM, NativeMethod,
    errors::Result,
    objects::{GlobalRef, JClass, JObject, WeakRef},
    sys::{JNI_FALSE, JNI_TRUE, jboolean, jfloat, jint, jlong},
};
use log::{debug, warn};
use std::{
    collections::BTreeMap,
    ffi::c_void,
    fmt::{Debug, Formatter},
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicI64, Ordering},
    },
};

use crate::{action::PlatformAction, adapter::Adapter, event::QueuedEvents};

struct InnerInjectingAdapter {
    adapter: Adapter,
    activation_handler: Box<dyn ActivationHandler + Send>,
    action_handler: Box<dyn ActionHandler + Send>,
}

impl Debug for InnerInjectingAdapter {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InnerInjectingAdapter")
            .field("adapter", &self.adapter)
            .field("activation_handler", &"ActivationHandler")
            .field("action_handler", &"ActionHandler")
            .finish()
    }
}

impl InnerInjectingAdapter {
    fn create_accessibility_node_info<'local>(
        &mut self,
        env: &mut JNIEnv<'local>,
        host: &JObject,
        virtual_view_id: jint,
    ) -> JObject<'local> {
        self.adapter.create_accessibility_node_info(
            &mut *self.activation_handler,
            env,
            host,
            virtual_view_id,
        )
    }

    fn find_focus<'local>(
        &mut self,
        env: &mut JNIEnv<'local>,
        host: &JObject,
        focus_type: jint,
    ) -> JObject<'local> {
        self.adapter
            .find_focus(&mut *self.activation_handler, env, host, focus_type)
    }

    fn perform_action(
        &mut self,
        virtual_view_id: jint,
        action: &PlatformAction,
    ) -> Option<QueuedEvents> {
        self.adapter
            .perform_action(&mut *self.action_handler, virtual_view_id, action)
    }

    fn on_hover_event(&mut self, action: jint, x: jfloat, y: jfloat) -> Option<QueuedEvents> {
        self.adapter
            .on_hover_event(&mut *self.activation_handler, action, x, y)
    }
}

/// What [`InjectingAdapter::new`] does with its host view, decided on the UI
/// thread from the accessibility delegate the view already has.
#[derive(Debug, PartialEq, Eq)]
enum Installing {
    /// The view has no delegate: the adapter's becomes it, with its hover
    /// listener.
    Install,
    /// The view has a delegate already - the application's own, or another
    /// adapter's. It is left in place and this adapter installs nothing, so
    /// no reader ever asks it for a node: it is never activated and publishes
    /// nothing. A reader of the view keeps what it had, and the application
    /// keeps running, where it used to panic on the UI thread.
    Decline,
}

fn installing(has_delegate: bool) -> Installing {
    if has_delegate {
        Installing::Decline
    } else {
        Installing::Install
    }
}

/// Whether the delegate a view holds, by the adapter handle it carries where
/// it is one of this crate's, is the one the adapter with `handle` installed.
/// A dropped adapter takes away its own delegate and never another's: one
/// that declined, or whose delegate was replaced since, leaves the view's in
/// place.
fn installed_by(delegate_handle: Option<jlong>, handle: jlong) -> bool {
    delegate_handle == Some(handle)
}

static NEXT_HANDLE: AtomicI64 = AtomicI64::new(0);
static HANDLE_MAP: Mutex<BTreeMap<jlong, Weak<Mutex<InnerInjectingAdapter>>>> =
    Mutex::new(BTreeMap::new());

fn inner_adapter_from_handle(handle: jlong) -> Option<Arc<Mutex<InnerInjectingAdapter>>> {
    let handle_map_guard = HANDLE_MAP.lock().unwrap();
    handle_map_guard.get(&handle).and_then(Weak::upgrade)
}

/// Local references created when posting to the UI thread from a thread
/// the adapter attached itself: the upgraded host view and the runnable.
const LOCAL_FRAME_CAPACITY: i32 = 2;

static NEXT_CALLBACK_HANDLE: AtomicI64 = AtomicI64::new(0);
#[allow(clippy::type_complexity)]
static CALLBACK_MAP: Mutex<
    BTreeMap<jlong, Box<dyn FnOnce(&mut JNIEnv, &JClass, &JObject) + Send>>,
> = Mutex::new(BTreeMap::new());

fn post_to_ui_thread(
    env: &mut JNIEnv,
    delegate_class: &JClass,
    host: &JObject,
    callback: impl FnOnce(&mut JNIEnv, &JClass, &JObject) + Send + 'static,
) {
    let handle = NEXT_CALLBACK_HANDLE.fetch_add(1, Ordering::Relaxed);
    CALLBACK_MAP
        .lock()
        .unwrap()
        .insert(handle, Box::new(callback));
    let runnable = env
        .call_static_method(
            delegate_class,
            "newCallback",
            "(Landroid/view/View;J)Ljava/lang/Runnable;",
            &[host.into(), handle.into()],
        )
        .unwrap()
        .l()
        .unwrap();
    env.call_method(
        host,
        "post",
        "(Ljava/lang/Runnable;)Z",
        &[(&runnable).into()],
    )
    .unwrap();
}

extern "system" fn run_callback<'local>(
    mut env: JNIEnv<'local>,
    class: JClass<'local>,
    host: JObject<'local>,
    handle: jlong,
) {
    let Some(callback) = CALLBACK_MAP.lock().unwrap().remove(&handle) else {
        return;
    };
    callback(&mut env, &class, &host);
}

extern "system" fn create_accessibility_node_info<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    adapter_handle: jlong,
    host: JObject<'local>,
    virtual_view_id: jint,
) -> JObject<'local> {
    let Some(inner_adapter) = inner_adapter_from_handle(adapter_handle) else {
        return JObject::null();
    };
    let mut inner_adapter = inner_adapter.lock().unwrap();
    inner_adapter.create_accessibility_node_info(&mut env, &host, virtual_view_id)
}

extern "system" fn find_focus<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    adapter_handle: jlong,
    host: JObject<'local>,
    focus_type: jint,
) -> JObject<'local> {
    let Some(inner_adapter) = inner_adapter_from_handle(adapter_handle) else {
        return JObject::null();
    };
    let mut inner_adapter = inner_adapter.lock().unwrap();
    inner_adapter.find_focus(&mut env, &host, focus_type)
}

extern "system" fn perform_action<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    adapter_handle: jlong,
    host: JObject<'local>,
    virtual_view_id: jint,
    action: jint,
    arguments: JObject<'local>,
) -> jboolean {
    let Some(action) = PlatformAction::from_java(&mut env, action, &arguments) else {
        return JNI_FALSE;
    };
    let Some(inner_adapter) = inner_adapter_from_handle(adapter_handle) else {
        return JNI_FALSE;
    };
    let mut inner_adapter = inner_adapter.lock().unwrap();
    let Some(events) = inner_adapter.perform_action(virtual_view_id, &action) else {
        return JNI_FALSE;
    };
    drop(inner_adapter);
    events.raise(&mut env, &host);
    JNI_TRUE
}

extern "system" fn on_hover_event<'local>(
    mut env: JNIEnv<'local>,
    _class: JClass<'local>,
    adapter_handle: jlong,
    host: JObject<'local>,
    action: jint,
    x: jfloat,
    y: jfloat,
) -> jboolean {
    let Some(inner_adapter) = inner_adapter_from_handle(adapter_handle) else {
        return JNI_FALSE;
    };
    let mut inner_adapter = inner_adapter.lock().unwrap();
    let Some(events) = inner_adapter.on_hover_event(action, x, y) else {
        return JNI_FALSE;
    };
    drop(inner_adapter);
    events.raise(&mut env, &host);
    JNI_TRUE
}

fn delegate_class(env: &mut JNIEnv) -> &'static JClass<'static> {
    static CLASS: OnceLock<GlobalRef> = OnceLock::new();
    let global = CLASS.get_or_init(|| {
        #[cfg(feature = "embedded-dex")]
        let class = {
            let dex_class_loader_class = env
                .find_class("dalvik/system/InMemoryDexClassLoader")
                .unwrap();
            let dex_bytes = include_bytes!("../classes.dex");
            let dex_buffer = unsafe {
                env.new_direct_byte_buffer(dex_bytes.as_ptr() as *mut u8, dex_bytes.len())
            }
            .unwrap();
            let dex_class_loader = env
                .new_object(
                    &dex_class_loader_class,
                    "(Ljava/nio/ByteBuffer;Ljava/lang/ClassLoader;)V",
                    &[(&dex_buffer).into(), (&JObject::null()).into()],
                )
                .unwrap();
            let class_name = env.new_string("dev.accesskit.android.Delegate").unwrap();
            let class_obj = env
                .call_method(
                    &dex_class_loader,
                    "loadClass",
                    "(Ljava/lang/String;)Ljava/lang/Class;",
                    &[(&class_name).into()],
                )
                .unwrap()
                .l()
                .unwrap();
            JClass::from(class_obj)
        };
        #[cfg(not(feature = "embedded-dex"))]
        let class = env.find_class("dev/accesskit/android/Delegate").unwrap();
        env.register_native_methods(
            &class,
            &[
                NativeMethod {
                    name: "runCallback".into(),
                    sig: "(Landroid/view/View;J)V".into(),
                    fn_ptr: run_callback as *mut c_void,
                },
                NativeMethod {
                    name: "createAccessibilityNodeInfo".into(),
                    sig:
                        "(JLandroid/view/View;I)Landroid/view/accessibility/AccessibilityNodeInfo;"
                            .into(),
                    fn_ptr: create_accessibility_node_info as *mut c_void,
                },
                NativeMethod {
                    name: "findFocus".into(),
                    sig:
                        "(JLandroid/view/View;I)Landroid/view/accessibility/AccessibilityNodeInfo;"
                            .into(),
                    fn_ptr: find_focus as *mut c_void,
                },
                NativeMethod {
                    name: "performAction".into(),
                    sig: "(JLandroid/view/View;IILandroid/os/Bundle;)Z".into(),
                    fn_ptr: perform_action as *mut c_void,
                },
                NativeMethod {
                    name: "onHoverEvent".into(),
                    sig: "(JLandroid/view/View;IFF)Z".into(),
                    fn_ptr: on_hover_event as *mut c_void,
                },
            ],
        )
        .unwrap();
        env.new_global_ref(class).unwrap()
    });
    global.as_obj().into()
}

/// High-level AccessKit Android adapter that injects itself into an Android
/// view without requiring the view class to be modified for accessibility.
///
/// This depends on the Java `dev.accesskit.android.Delegate` class, the source
/// code for which is in this crate's `java` directory. If the `embedded-dex`
/// feature is enabled, then that class is loaded from a prebuilt `.dex` file
/// that this crate embeds. Otherwise, it's simply assumed that the class
/// is in the application package. None of this type's public functions
/// make assumptions about whether they're called from the Android UI thread.
/// As such, some requests are posted to the UI thread and handled
/// asynchronously.
pub struct InjectingAdapter {
    vm: JavaVM,
    delegate_class: &'static JClass<'static>,
    host: WeakRef,
    handle: jlong,
    inner: Arc<Mutex<InnerInjectingAdapter>>,
}

impl Debug for InjectingAdapter {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InnerInjectingAdapter")
            .field("vm", &self.vm)
            .field("delegate_class", &self.delegate_class)
            .field("host", &"WeakRef")
            .field("handle", &self.handle)
            .field("inner", &self.inner)
            .finish()
    }
}

impl InjectingAdapter {
    /// Creates an adapter for `host`, installing it as the view's
    /// accessibility delegate and hover listener on the UI thread.
    ///
    /// A view that already has an accessibility delegate keeps it: the
    /// adapter logs a warning, installs nothing, and stays inert, rather than
    /// panicking on the UI thread. An adapter replacing one on the same view
    /// is therefore created after the old one is dropped, whose removal of its
    /// own delegate is posted to the UI thread first.
    pub fn new(
        env: &mut JNIEnv,
        host: &JObject,
        activation_handler: impl 'static + ActivationHandler + Send,
        action_handler: impl 'static + ActionHandler + Send,
    ) -> Self {
        let inner = Arc::new(Mutex::new(InnerInjectingAdapter {
            adapter: Adapter::default(),
            activation_handler: Box::new(activation_handler),
            action_handler: Box::new(action_handler),
        }));
        let handle = NEXT_HANDLE.fetch_add(1, Ordering::Relaxed);
        HANDLE_MAP
            .lock()
            .unwrap()
            .insert(handle, Arc::downgrade(&inner));
        let delegate_class = delegate_class(env);
        post_to_ui_thread(
            env,
            delegate_class,
            host,
            move |env, delegate_class, host| {
                let prev_delegate = env
                    .call_method(
                        host,
                        "getAccessibilityDelegate",
                        "()Landroid/view/View$AccessibilityDelegate;",
                        &[],
                    )
                    .unwrap()
                    .l()
                    .unwrap();
                if installing(!prev_delegate.is_null()) == Installing::Decline {
                    warn!(
                        "the host view already has an accessibility delegate; \
                         leaving it in place and installing none"
                    );
                    return;
                }
                let delegate = env
                    .new_object(delegate_class, "(J)V", &[handle.into()])
                    .unwrap();
                env.call_method(
                    host,
                    "setAccessibilityDelegate",
                    "(Landroid/view/View$AccessibilityDelegate;)V",
                    &[(&delegate).into()],
                )
                .unwrap();
                env.call_method(
                    host,
                    "setOnHoverListener",
                    "(Landroid/view/View$OnHoverListener;)V",
                    &[(&delegate).into()],
                )
                .unwrap();
            },
        );
        Self {
            vm: env.get_java_vm().unwrap(),
            delegate_class,
            host: env.new_weak_ref(host).unwrap().unwrap(),
            handle,
            inner,
        }
    }

    /// If and only if the tree has been initialized, call the provided function
    /// and apply the resulting update. Note: If the caller's implementation of
    /// [`ActivationHandler::request_initial_tree`] initially returned `None`,
    /// the [`TreeUpdate`] returned by the provided function must contain
    /// a full tree.
    ///
    /// This method may be called from any thread. If the calling thread
    /// isn't attached to the JVM, it's attached for the duration of the call,
    /// which is expensive; callers that update frequently from a native
    /// thread should attach that thread permanently.
    pub fn update_if_active(&mut self, update_factory: impl FnOnce() -> TreeUpdate) {
        let events = self
            .inner
            .lock()
            .unwrap()
            .adapter
            .update_if_active(update_factory);
        let Some(events) = events else {
            return;
        };
        self.attach_and_post_to_ui_thread(|env, _delegate_class, host| {
            events.raise(env, host);
        })
        .unwrap();
    }

    fn attach_and_post_to_ui_thread(
        &self,
        callback: impl FnOnce(&mut JNIEnv, &JClass, &JObject) + Send + 'static,
    ) -> Result<()> {
        let mut env = self.vm.attach_current_thread()?;
        env.with_local_frame(LOCAL_FRAME_CAPACITY, |env| {
            let Some(host) = self.host.upgrade_local(env)? else {
                return Ok(());
            };
            post_to_ui_thread(env, self.delegate_class, &host, callback);
            Ok(())
        })
    }
}

fn uninstall_delegate(env: &mut JNIEnv, delegate_class: &JClass, host: &JObject, handle: jlong) {
    let prev_delegate = env
        .call_method(
            host,
            "getAccessibilityDelegate",
            "()Landroid/view/View$AccessibilityDelegate;",
            &[],
        )
        .unwrap()
        .l()
        .unwrap();
    let delegate_handle = if prev_delegate.is_null()
        || !env.is_instance_of(&prev_delegate, delegate_class).unwrap()
    {
        None
    } else {
        Some(
            env.get_field(&prev_delegate, "adapterHandle", "J")
                .unwrap()
                .j()
                .unwrap(),
        )
    };
    if !installed_by(delegate_handle, handle) {
        return;
    }
    let null = JObject::null();
    env.call_method(
        host,
        "setAccessibilityDelegate",
        "(Landroid/view/View$AccessibilityDelegate;)V",
        &[(&null).into()],
    )
    .unwrap();
    env.call_method(
        host,
        "setOnHoverListener",
        "(Landroid/view/View$OnHoverListener;)V",
        &[(&null).into()],
    )
    .unwrap();
}

impl Drop for InjectingAdapter {
    fn drop(&mut self) {
        let handle = self.handle;
        if let Err(err) = self.attach_and_post_to_ui_thread(move |env, delegate_class, host| {
            uninstall_delegate(env, delegate_class, host, handle)
        }) {
            debug!("error dropping InjectingAdapter: {:#?}", err);
        }
        HANDLE_MAP.lock().unwrap().remove(&self.handle);
    }
}

#[cfg(test)]
mod tests {
    use super::{Installing, installed_by, installing};

    #[test]
    fn a_view_with_a_delegate_is_declined_and_one_without_is_installed() {
        assert_eq!(installing(true), Installing::Decline);
        assert_eq!(installing(false), Installing::Install);
    }

    #[test]
    fn only_the_adapter_that_installed_a_delegate_takes_it_away() {
        assert!(installed_by(Some(3), 3));
        assert!(!installed_by(Some(4), 3), "another adapter's delegate");
        assert!(!installed_by(None, 3), "no delegate of this crate's");
    }
}
