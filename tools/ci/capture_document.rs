
impl Document {
    // Fixture only, published to the hosted runner without changing release sources.
    pub(crate) fn import_fixture(&mut self, cmd: &str, params: serde_json::Value) {
        let mut peer = self.stage().snapshot_reader()().unwrap();
        let uploader = bae_model::AuthorId::new("user:lin").unwrap();
        let id = peer.edit_target().clone();
        let v = peer.sublayer(&id).unwrap().version();
        let mut registry = bae_model::CommandRegistry::with_builtins();
        bae_motion::register_commands(&mut registry);
        registry.execute(&mut peer,&uploader,cmd,params).unwrap();
        let bytes = peer.sublayer(&id).unwrap().export_updates(&v).unwrap();
        let event=self.project.stage.import_updates(&id,&bytes).unwrap();
        assert_eq!(event.origin,bae_model::EventOrigin::Remote);
        assert!(!event.changes.is_empty());
        eprintln!("Received {cmd}, {} changes",event.changes.len());
    }
}
