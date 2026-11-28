use jni::objects::{JClass, JObject, JValue};
use jni::{JNIEnv, JavaVM};

fn with_env<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<R>,
{
    let ctx = ndk_context::android_context();
    let vm = unsafe { JavaVM::from_raw(ctx.vm().cast()) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;
    let activity = unsafe { JObject::from_raw(ctx.context().cast()) };
    // Der Context ist eine globale Referenz aus ndk-context und darf nicht
    // als Local-Ref freigegeben werden.
    let activity = std::mem::ManuallyDrop::new(activity);

    let result = env.with_local_frame(16, |env| f(env, &activity));
    if let Err(err) = &result {
        log::error!("JNI-Fehler: {:?}", err);
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_describe();
            let _ = env.exception_clear();
        }
    }
    result.ok()
}

fn find_bridge_class<'a>(
    env: &mut JNIEnv<'a>,
    context: &JObject,
) -> jni::errors::Result<JClass<'a>> {
    // Native Threads sehen sonst nur den Bootstrap-ClassLoader.
    let class_loader = env
        .call_method(context, "getClassLoader", "()Ljava/lang/ClassLoader;", &[])?
        .l()?;
    let class_name = env.new_string("com.rustle.explorer.AndroidBridge")?;
    let class_obj = env
        .call_method(
            &class_loader,
            "loadClass",
            "(Ljava/lang/String;)Ljava/lang/Class;",
            &[JValue::Object(&class_name)],
        )?
        .l()?;
    Ok(JClass::from(class_obj))
}

pub fn has_all_files_access() -> bool {
    with_env(|env, context| {
        let class = find_bridge_class(env, context)?;
        let granted = env
            .call_static_method(
                class,
                "hasAllFilesAccess",
                "(Landroid/content/Context;)Z",
                &[JValue::Object(context)],
            )?
            .z()?;
        Ok(granted)
    })
    .unwrap_or(false)
}

pub fn request_all_files_access() {
    let _ = with_env(|env, context| {
        let class = find_bridge_class(env, context)?;
        env.call_static_method(
            class,
            "requestAllFilesAccess",
            "(Landroid/content/Context;)V",
            &[JValue::Object(context)],
        )?;
        Ok(())
    });
}

pub fn open_file(path: &str, mime: &str) {
    let _ = with_env(|env, context| {
        let class = find_bridge_class(env, context)?;
        let java_path = env.new_string(path)?;
        let java_mime = env.new_string(mime)?;
        env.call_static_method(
            class,
            "openFile",
            "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;)V",
            &[
                JValue::Object(context),
                JValue::Object(&java_path),
                JValue::Object(&java_mime),
            ],
        )?;
        Ok(())
    });
}

pub fn insets_dp() -> (f32, f32) {
    with_env(|env, context| {
        let top_class = find_bridge_class(env, context)?;
        let top = env
            .call_static_method(
                top_class,
                "topInset",
                "(Landroid/content/Context;)F",
                &[JValue::Object(context)],
            )?
            .f()?;
        let bottom_class = find_bridge_class(env, context)?;
        let bottom = env
            .call_static_method(
                bottom_class,
                "bottomInset",
                "(Landroid/content/Context;)F",
                &[JValue::Object(context)],
            )?
            .f()?;
        Ok((top, bottom))
    })
    .unwrap_or((0.0, 0.0))
}

pub fn back_request_seq() -> i64 {
    with_env(|env, context| {
        let class = find_bridge_class(env, context)?;
        let seq = env
            .call_static_method(
                class,
                "backRequestSeq",
                "(Landroid/content/Context;)J",
                &[JValue::Object(context)],
            )?
            .j()?;
        Ok(seq)
    })
    .unwrap_or(0)
}

pub fn finish_activity() {
    let _ = with_env(|env, context| {
        let class = find_bridge_class(env, context)?;
        env.call_static_method(
            class,
            "finishActivity",
            "(Landroid/content/Context;)V",
            &[JValue::Object(context)],
        )?;
        Ok(())
    });
}
