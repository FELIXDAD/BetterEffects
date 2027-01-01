    #[test]
    fn native_invite_and_migrate_a_live_document() {
        use bae_platform::{connections::Peer, invitation::{Invitation, host::Identity, tls::race}};
        use std::{net::{Shutdown, TcpListener, TcpStream}, sync::{Mutex, atomic::{AtomicU16, Ordering}}};
        use serde_json::json;
        let root = tempfile::tempdir().unwrap();
        let mut config = bae_hub::HubConfig::new(root.path());
        let owner = std::env::var("BAE_CI_OWNER").expect("temporary owner");
        config.tokens.push(bae_hub::TokenConfig {
            name:"owner".into(), token:owner.clone(), access:bae_hub::Access::Write,
            projects: Some(vec!["film".to_string()]),
        });
        let identity = Identity::local().expect("native TLS");
        let pin=identity.fingerprint.clone();
        let lan = TcpListener::bind(("127.0.0.1",0)).unwrap();
        let vpn = TcpListener::bind(("127.0.0.1",0)).unwrap();
        let lan_port = lan.local_addr().unwrap().port();
        let vpn_port = vpn.local_addr().unwrap().port();
        let route = Arc::new(AtomicU16::new(lan_port));
        let active = Arc::new(Mutex::new(Vec::<TcpStream>::new()));
        let r = route.clone();
        let pool = active.clone();
        let hub = bae_hub::start_secure(config, vec![lan,vpn], Arc::new(move |s| {
            let port = s.local_addr().ok()?.port();
            {
                let mut connections = pool.lock().ok()?;
                if port != r.load(Ordering::Acquire) { return None; }
                connections.push(s.try_clone().ok()?);
            }
            identity.accept(s).map(crate::team_host::wrap_test_peer)
        })).expect("start");
        let addresses = vec![format!("192.168.252.253:{lan_port}"),format!("100.79.252.253:{vpn_port}")];
        let request = |token, body| race(&addresses,&pin).expect("verify").request(token,body);
        let grant = request(Some(owner.as_str()),json!({"op":"invite","project":"film","access":"write","uses":1,"hours":24})).expect("issue");
        let url = Invitation {project:"film".to_string(),addresses:addresses.clone(), fingerprint:pin.clone(),ticket:grant["ticket"].as_str().unwrap().to_string()}.web_link();
        let invite = Invitation::parse(&url).expect("read link");
        let redeem = json!({"op":"redeem","project":"film","name":"B","ticket":invite.ticket});
        let member = race(&invite.addresses,&invite.fingerprint).expect("pinned").request(None,redeem.clone()).expect("join");
        assert!(request(None,redeem).is_err());
        let mut a = Document::new(None);
        let mut b = Document::new(None);
        let wake:Arc<dyn Fn()+Send+Sync> = Arc::new(|| {});
        let left = Peer::new(addresses.clone(),pin.clone());
        let right = Peer::new(invite.addresses,invite.fingerprint);
        create(&mut a,"/Original");
        a.secure_hub(left.clone(),"film".into(),Some(owner.clone()), ClientId::new("alice").unwrap(),wake.clone(),false);
        b.secure_hub(right.clone(),"film".into(),Some(member["key"].as_str().unwrap().to_owned()), ClientId::new("bob").unwrap(),wake,true);
        sync_until(&mut a,&mut b,|_,b|has(b,"/Original"));
        create(&mut b,"/ByGuest");
        sync_until(&mut a,&mut b,|a,_|has(a,"/ByGuest"));
        assert!(left.selected()==Some(addresses[0].as_str()) && right.selected()==Some(addresses[0].as_str()));
        route.store(vpn_port,Ordering::Release);
        for s in active.lock().unwrap().drain(..) { let _=s.shutdown(Shutdown::Both); }
        create(&mut a,"/AfterSwitch");
        sync_until(&mut a,&mut b,|_,b|has(b,"/AfterSwitch") && left.selected()==Some(addresses[1].as_str()) && right.selected()==Some(addresses[1].as_str()));
        let rows=request(Some(owner.as_str()),json!({"op":"members","project":"film"})).expect("members");
        assert!(rows["members"][0]["online"]==true);
        let revoked=request(Some(owner.as_str()),json!({"op":"remove","project":"film","id":member["id"]})).expect("remove");
        assert!(revoked["removed"]==true);
        let online=|d:&Document|d.sharing().and_then(|s|s.connection()).is_some_and(|c|c.is_online());
        sync_until(&mut a,&mut b,|a,b|online(a)&&!online(b));
        b.stop_sharing();
        a.stop_sharing();
        hub.shutdown();
    }
