use std::collections::HashSet;

use lopdf::{Document, Object, ObjectId};

/// Which optional content groups are switched off in the default configuration.
pub fn hidden_ocgs(doc: &Document) -> HashSet<ObjectId> {
    let mut hidden = HashSet::new();
    let Some(props) =
        doc.catalog().ok().and_then(|c| c.get_deref(b"OCProperties", doc).ok()).and_then(|o| o.as_dict().ok())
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

#[derive(Debug, Clone, PartialEq)]
pub struct LayerInfo {
    pub name: String,
    pub visible: bool,
}

/// All layers declared in the catalog, in /OCGs order.
pub fn list(doc: &Document, hidden: &HashSet<ObjectId>) -> Vec<LayerInfo> {
    let ocgs = doc
        .catalog()
        .ok()
        .and_then(|c| c.get_deref(b"OCProperties", doc).ok())
        .and_then(|o| o.as_dict().ok())
        .and_then(|p| p.get_deref(b"OCGs", doc).ok())
        .and_then(|o| o.as_array().ok());
    let Some(ocgs) = ocgs else { return vec![] };
    ocgs.iter()
        .filter_map(|o| o.as_reference().ok())
        .filter_map(|id| {
            let d = doc.get_dictionary(id).ok()?;
            let name = d.get(b"Name").and_then(Object::as_str).map(crate::obj::text_string).unwrap_or_default();
            Some(LayerInfo { name, visible: !hidden.contains(&id) })
        })
        .collect()
}
