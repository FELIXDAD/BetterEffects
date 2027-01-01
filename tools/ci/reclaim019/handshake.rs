// This helper is appended to the existing platform handshake implementation in the test binary.
pub fn bench() {
    let dir = std::path::PathBuf::from(std::env::var_os("BAE_TLS_TEST_DIR").unwrap());
    let identity = native_tls::Identity::from_pkcs12(
        &std::fs::read(dir.join("server.p12")).unwrap(),
        "test-only",
    )
    .unwrap();
    let pin = std::fs::read_to_string(dir.join("pin.txt")).unwrap();
    let acceptor = native_tls::TlsAcceptor::new(identity).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        for _ in 0..13 {
            let mut stream = acceptor.accept(listener.accept().unwrap().0).unwrap();
            let mut bytes = [0; 5];
            stream.read_exact(&mut bytes).unwrap();
            assert_eq!(&bytes, b"hello");
            stream.write_all(b"ok").unwrap();
            stream.flush().unwrap();
        }
    });
    let connect = || {
        let mut socket = establish(
            TcpStream::connect(addr).unwrap(),
            "localhost",
            Some(pin.trim()),
        )
        .unwrap()
        .0;
        socket.write_all(b"hello").unwrap();
        socket.flush().unwrap();
        let mut answer = [0; 2];
        socket.read_exact(&mut answer).unwrap();
        assert_eq!(&answer, b"ok");
    };
    connect();
    super::measure("tls", 12, connect);
    server.join().unwrap();
}
