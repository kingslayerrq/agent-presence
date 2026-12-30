use presence_core::Card;
use serde_json::{Map, Value, json};

/// The card in Discord's own terms. Missing parts are left out, because
/// Discord turns down empty ones.
pub fn activity(card: &Card) -> Value {
    let mut assets = Map::new();
    assets.insert("large_image".into(), json!(card.large_image));
    set(&mut assets, "large_text", &card.large_text);
    set(&mut assets, "small_image", &card.small_image);
    set(&mut assets, "small_text", &card.small_text);

    let mut activity = Map::new();
    activity.insert("type".into(), json!(0));
    activity.insert("name".into(), json!(card.name));
    set(&mut activity, "details", &card.details);
    set(&mut activity, "state", &card.state);
    if card.details.is_some() {
        // The member list shows what is happening instead of the agent's name.
        activity.insert("status_display_type".into(), json!(2));
    }
    activity.insert("assets".into(), Value::Object(assets));
    if let Some(start) = card.started_at {
        activity.insert("timestamps".into(), json!({ "start": start }));
    }
    if let Some(button) = &card.button {
        let button = json!({ "label": button.label, "url": button.link });
        activity.insert("buttons".into(), json!([button]));
    }
    Value::Object(activity)
}

fn set(object: &mut Map<String, Value>, name: &str, value: &Option<String>) {
    if let Some(value) = value {
        object.insert(name.into(), json!(value));
    }
}
