// Runs `run-1.jsx`, `run-2.jsx` … of the folder BAE_TURNS as they come (round_trip.py). A script that
// `AfterFX.exe -so` is given goes to whichever After Effects is on top; this one is in its own.
(function () {
    var turn = 1, busy = false;
    $.global.BAE_NEXT_TURN = function () {
        var file = new File(BAE_TURNS + "/run-" + turn + ".jsx");
        if (busy || !file.exists) return;
        busy = true;
        turn++;
        try { $.evalFile(file); } finally { busy = false; }
    };
    app.exitAfterLaunchAndEval = false;
    app.scheduleTask("BAE_NEXT_TURN()", 40, true);
})();
