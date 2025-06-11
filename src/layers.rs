use std::collections::HashSet;

use lopdf::{Document, Object, ObjectId};

/// Which optional content groups are switched off in the default configuration.
pub fn hidden_ocgs(doc: &Document) -> HashSet<ObjectId> {
    let mut hidden = HashSet::new();
    let Some(props) = doc.catalog().ok().and_then(|c| c.get_deref(b"OCProperties", doc).ok()).and_then(|o| o.as_dict().ok())
    else {
        return hidden;
    };
    let refs = |o: Option<&Object>| -> Vec<ObjectId> {
        o.and_then(|o| doc.dereference(o).ok())
            .and_then(|(_, o)| o.as_array().ok())
            .map(|a| a.iter().filter_map(|x| x.as_reference().ok()).collect())
            .unwrap_or_default()
    };
    let all = refs(props.get(b"OCGs").ok());
    let Some(d) = props.get_deref(b"D", doc).ok().and_then(|o| o.as_dict().ok()) else {
        return hidden;
    };
    // BaseState /OFF: everything is off unless listed in /ON
    if d.get(b"BaseState").and_then(Object::as_name).ok() == Some(b"OFF") {
        let on = refs(d.get(b"ON").ok());
        hidden.extend(all.into_iter().filter(|id| !on.contains(id)));
    }
    hidden.extend(refs(d.get(b"OFF").ok()));
    hidden
}
