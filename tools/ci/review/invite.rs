impl Form {
    pub(crate) fn sample(scene: &str, mut team: Team) -> Self {
        if scene == "paste" {
            return Self {
                choices: vec![team],
                ..Default::default()
            };
        }
        if scene == "issued"
            && let Place::Secure(peer) = &mut team.place
        {
            peer.hosted = true;
        }
        let mut f = Self::issue(team);
        f.probing = Some(mpsc::channel().1);
        f.routes = vec![(0, "studio.test:7341".into())];
        if scene == "issued" {
            f.generated = Some((String::new(), "123456".into()));
        }
        if matches!(scene, "members" | "remove-member") {
            let mut list=members::List::from_response(&serde_json::json!({"members":[
                {"id":"a7f21c45-0000-4000-8000-000000000001","name":"Lin","access":"write","online":true},
                {"id":"ce91318f-0000-4000-8000-000000000002","name":"Kai","access":"read","online":true},
                {"id":"a5ab4291-0000-4000-8000-000000000003","name":"River","access":"write","online":false}
            ]})).unwrap();
            if scene == "remove-member" {
                list.review_remove();
            }
            f.members = Some(list);
        }
        f
    }
}
