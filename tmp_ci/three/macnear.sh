# macnear.sh: on GitHub's Mac: #3147 (this tree): the uneven movies by the table, new readers alone, and what goes by frames: video, trims, playback, sound, orientation; clippy; #3059 on top where it merges
t() { echo "-- $* ($((SECONDS/60)) min)"; cargo test --no-fail-fast "$@" 2>&1 | grep "^test .*FAILED\|test result\|panicked\|^error\|are wrong\|SKIP\|mac|" -A2 | cut -c1-420 | tail -${N:-60}; }
cp tmp_ci/zz_readers.rs crates/bae-media/tests/; echo "== #3147"; t -p bae-media --test uneven_movies -- --nocapture --skip the_decoder_component; N=140 t -p bae-media --test zz_readers -- --nocapture
t -p bae-media --test edited_movies --test video --test trim_movie --test trim_sound --test movie_audio --test playback --test orientation --test prores_movie; t -p bae-media --lib apple; cargo clippy -p bae-media --all-targets -- -D warnings 2>&1 | grep "^error\|^warning\|Finished" -A8 | tail -30
echo "== end ($((SECONDS/60)) min)"
