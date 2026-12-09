use std::{thread, time::Duration};

use zbus::{
    blocking::{Connection, Proxy},
    zvariant::{OwnedValue, Value},
};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const SETTINGS: &str = "org.freedesktop.portal.Settings";
const NAMESPACE: &str = "org.freedesktop.appearance";
const KEY: &str = "color-scheme";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scheme {
    Light,
    Dark,
}

fn scheme_from_value(value: &Value<'_>) -> Option<Scheme> {
    match value {
        Value::U32(1) => Some(Scheme::Dark),
        Value::U32(_) => Some(Scheme::Light),
        Value::Value(inner) => scheme_from_value(inner),
        _ => None,
    }
}

pub(crate) fn watch(mut on_change: impl FnMut(Scheme) + Send + 'static) {
    let _ = thread::Builder::new()
        .name("xdg-portal-theme".into())
        .spawn(move || {
            loop {
                if let Err(error) = watch_session(&mut on_change) {
                    eprintln!("XDGテーマ通知を受信できません。再接続します: {error}");
                    thread::sleep(Duration::from_secs(2));
                }
            }
        });
}

fn watch_session(on_change: &mut impl FnMut(Scheme)) -> zbus::Result<()> {
    let connection = Connection::session()?;
    let proxy = Proxy::new(&connection, PORTAL, PATH, SETTINGS)?;

    // Subscribe first, then read the initial value so a change cannot be lost
    // between the initial query and signal registration.
    let mut changes = proxy.receive_signal("SettingChanged")?;
    if let Ok(value) = proxy.call::<_, _, OwnedValue>("Read", &(NAMESPACE, KEY)) {
        if let Some(scheme) = scheme_from_value(&value) {
            on_change(scheme);
        }
    }

    for message in &mut changes {
        let body = message.body();
        let Ok((namespace, key, value)) = body.deserialize::<(String, String, Value<'_>)>() else {
            continue;
        };
        if namespace == NAMESPACE && key == KEY {
            if let Some(scheme) = scheme_from_value(&value) {
                on_change(scheme);
            }
        }
    }

    Err(zbus::Error::Failure(
        "XDG設定のシグナルストリームが終了しました".into(),
    ))
}
