//! The fields of every released minor version stay as they were released: a file written by an
//! earlier version is read by them. New fields get a minor version of their own; after a release
//! the lines of its new versions are added to `fixtures/released_fields.txt`.

#![allow(clippy::unwrap_used, reason = "test code")]

#[test]
fn released_minor_versions_keep_their_fields() {
    let types = archbuilder_model::types().unwrap();
    for line in include_str!("fixtures/released_fields.txt").lines() {
        let mut words = line.split(' ');
        let (key, minor) = (words.next().unwrap(), words.next().unwrap());
        let released: Vec<&str> = words.collect();
        let minor: u32 = minor.parse().unwrap();
        let declared: Vec<&str> = types
            .iter()
            .filter(|d| d.key.as_str() == key)
            .flat_map(|d| &d.schema.fields)
            .filter(|f| f.since_minor == minor)
            .map(|f| f.name.as_str())
            .collect();
        assert_eq!(declared, released, "{key} minor version {minor}");
    }
}
