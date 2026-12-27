use gtk4::gdk;
use gtk4::glib;
use libadwaita as adw;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

static AVATAR_CACHE: OnceLock<Mutex<HashMap<String, Vec<u8>>>> = OnceLock::new();

fn cache() -> &'static Mutex<HashMap<String, Vec<u8>>> {
    AVATAR_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Applies a user's display name and optional `profile_pic_url` to an `adw::Avatar`.
/// Immediately renders initials, then asynchronously fetches and caches the profile photo.
pub fn load_avatar_image(
    avatar: &adw::Avatar,
    display_name: &str,
    pic_url: Option<&str>,
    rt: &tokio::runtime::Handle,
) {
    avatar.set_text(Some(display_name));
    avatar.set_show_initials(true);

    let Some(url) = pic_url.filter(|u| u.starts_with("http://") || u.starts_with("https://"))
    else {
        avatar.set_custom_image(None::<&gdk::Paintable>);
        return;
    };

    // Fast path: already cached in memory
    if let Ok(guard) = cache().lock() {
        if let Some(bytes) = guard.get(url) {
            if let Ok(tex) = gdk::Texture::from_bytes(&glib::Bytes::from(bytes)) {
                avatar.set_custom_image(Some(&tex));
                return;
            }
        }
    }

    let url_owned = url.to_string();
    let (tx, rx) = async_channel::bounded::<Vec<u8>>(1);
    rt.spawn(async move {
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(8))
            .build();
        let Ok(client) = client else {
            return;
        };
        if let Ok(resp) = client.get(&url_owned).send().await {
            if resp.status().is_success() {
                if let Ok(bytes) = resp.bytes().await {
                    let vec = bytes.to_vec();
                    if let Ok(mut guard) = cache().lock() {
                        guard.insert(url_owned, vec.clone());
                    }
                    let _ = tx.try_send(vec);
                }
            }
        }
    });

    let avatar_c = avatar.clone();
    glib::spawn_future_local(async move {
        if let Ok(bytes) = rx.recv().await {
            if let Ok(tex) = gdk::Texture::from_bytes(&glib::Bytes::from(&bytes)) {
                avatar_c.set_custom_image(Some(&tex));
            }
        }
    });
}
