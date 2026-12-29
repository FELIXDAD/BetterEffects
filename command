for b in 0 8; do BAE_BUSY=$b cargo test --locked -p bae-media --lib -- --ignored --nocapture which_picture_comes 2>&1 | grep -a "^OTHER\|^SUM\|^error\|panicked\|test result" | cut -c1-520; done
