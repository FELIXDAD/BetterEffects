"""Marketplace actions. Verify the actual installed record, not a transient notification."""
import re

from market_desktop import ALL, PANEL, PEN, note, press, until

NAMES = {PANEL: "Align positions", PEN: "B-Spline Pen"}
AGREE = "^Allow and Install$"


def button(action, item):
    return "^" + re.escape(action + " " + NAMES[item]) + "$"


def check_installed(ui, item, version):
    record = ui.record(item)
    assert record and record["version"] == version and record["manifest"], (item, version, record)
    assert record["approved"], ("no recorded permission", item, record)
    note("installed", id=item, **record)


def ask(ui, item, version, cancel=False):
    until(lambda: ui.boxes(AGREE) or ui.record(item).get("version") == version, 24, "no confirmation or record")
    if not ui.boxes(AGREE):
        raise AssertionError(("installed without asking",item,ui.record(item)))
    title = re.escape(NAMES[item]) + r"\s+" + re.escape(version) + " requests these permissions"
    rows = ui.shot(("deny-" if cancel else "grant-") + item.split(".")[-1])
    labels = [r[0] for r in rows]
    assert any(re.search(title, s, re.I) for s in labels), ("unexpected permission request", labels[-20:])
    assert any("edit the project" in s.lower() for s in labels), "no project-write disclosure"
    if item == PEN:
        assert any("store extension data" in s.lower() for s in labels), "no storage disclosure"
    assert item in labels, "different extension identifier"
    if not cancel:
        assert not any(re.search("Connect to .+ and send|Start other programs|clipboard|arrange files", s, re.I)
                       for s in labels if len(s) > 24), "unplanned access"
    if version == "1.0.0":
        assert not ui.record(item), "published before approval"
    ui.click("^Cancel$" if cancel else AGREE)
    until(lambda: not ui.boxes(AGREE), 12, "consent prompt did not close")


def filter_cards(ui, word):
    ui.filtered = bool(word)
    from bae_window import write
    ui.click(ALL)
    _, left, top, right, bottom = ui.find("^Install from File")
    x = ui.find(ALL)[3] + 105 * ui.app.scale()
    assert x < left
    ui.click_at((x, (top+bottom)/2), "Find a plug-in")
    press("Ctrl+A")
    press("Delete")
    if word:
        write(word)
    ui.d.settle(2)


def card(ui, item):
    ui.click(ALL)
    if not ui.find(button("Install", item), 5, required=False):
        filter_cards(ui, NAMES[item])
    ui.click(button("Install", item))


def browse(ui):
    ui.open()
    if not ui.find(button("Install", PANEL), 7, required=False):
        filter_cards(ui, NAMES[PANEL])
    ui.find(button("Install", PANEL), 36)
    assert not ui.record(PANEL) and not ui.record(PEN)
    ui.shot("browse")
    ui.click("^Align positions$")
    ui.find("^Back$")
    ui.shot("details")
    ui.click("^Back$")
    ui.find(button("Install", PANEL))


def decline(ui):
    ui.open()
    card(ui, PANEL)
    ask(ui, PANEL, "1.0.0", cancel=True)
    ui.find(button("Install", PANEL))
    ui.shot("permission-cancelled")
    assert not ui.record(PANEL), "cancellation installed the panel"


def install(ui, item, version="1.0.0"):
    ui.open()
    card(ui, item)
    ask(ui, item, version)
    until(lambda: ui.record(item).get("manifest"), 45, "no installed manifest")
    check_installed(ui, item, version)
    activation = button("Enable", item)
    if ui.find(activation, 2, required=False):
        ui.click(activation)
    ui.shot("installed-" + item.split(".")[-1])
    if getattr(ui, "filtered", False):
        filter_cards(ui, "")


def mine(ui):
    ui.open()
    if not ui.find("^From After Effects$", .6, required=False):
        ui.click("^Installed$")
    ui.find("^From After Effects$")
    if ui.find("^All$", 1, required=False):
        ui.click("^All$")
    ui.find("^Check Now$|^Checking[.]{3}$", 12)


def check_both(ui, version, tag):
    mine(ui)
    ui.shot(tag)
    for item in (PANEL, PEN):
        check_installed(ui, item, version if item == PANEL else "1.0.0")
        ui.find(button("Enabled", item), 5)


def compass(ui):
    mine(ui)
    ui.click("^From After Effects$")
    remove, restore = "^Uninstall Market Compass$", "^Restore Market Compass$"
    if not ui.find(remove, 5, required=False) and ui.find("^Search Again$", 2, required=False):
        ui.click("^Search Again$")
    ui.find(remove, 18)
    ui.shot("ae-script")
    ui.click(remove)
    ui.find("^Remove from BAE$")
    ui.shot("ae-remove-question")
    ui.click("^Remove from BAE$")
    ui.find("^Removed$")
    assert not ui.boxes(remove), "active entry still visible"
    ui.shot("ae-removed")
    if not ui.find(restore, .4, required=False):
        ui.click("^Removed$")
    ui.find(restore)
    ui.shot("ae-restore")
    ui.click(restore)
    ui.find(remove, 14)
    assert not ui.boxes(restore)
    ui.shot("ae-restored")


def update(ui, publish):
    mine(ui)
    check_installed(ui, PANEL, "1.0.0")
    publish()
    note("service", mode="v2")
    ui.click("^Check Now$", 26)
    update_one = button("Update", PANEL)
    def state():
        return (ui.boxes(update_one) or ui.boxes(r"^Update All \(1\)$")
                or ui.record(PANEL).get("version") == "1.1.0")
    until(state, 40, "no advertised or applied panel update")
    ui.shot("update-available")
    if ui.record(PANEL).get("version") != "1.1.0":
        if ui.boxes(update_one):
            ui.click(update_one)
        else:
            ui.click(r"^Update All \(1\)$")
        until(lambda: ui.boxes(AGREE) or ui.record(PANEL).get("version") == "1.1.0",
              34, "no response to update")
        if ui.boxes(AGREE):
            ask(ui, PANEL, "1.1.0")
    until(lambda: ui.record(PANEL).get("version") == "1.1.0", 40, "no version 1.1.0")
    check_installed(ui, PANEL, "1.1.0")
    ui.shot("updated")


def after_restart(ui):
    check_both(ui, "1.1.0", "after-restart")
    ui.click("^From After Effects$")
    ui.find("^Uninstall Market Compass$", 20)
    ui.shot("ae-after-restart")


def offline(ui):
    ui.open()
    ui.click(ALL)
    offline_text = r"cannot be reached|cannot connect|[Oo]ffline|[Uu]nable to reach|^Try Again$"
    if not ui.find(offline_text, 7, required=False):
        mine(ui)
        ui.click("^Check Now$", 25)
        ui.click(ALL)
    visible = ui.find(offline_text, 20, required=False)
    ui.shot("offline-catalog", {"notice": bool(visible)})
    ui.find("^Align positions$")
    ui.find("^B-Spline Pen$")
    check_both(ui, "1.1.0", "offline-installed")
    assert visible, "no offline notification in the accessible labels"


def decline_wider_access(ui, publish):
    mine(ui)
    check_installed(ui, PANEL, "1.1.0")
    previous = ui.record(PANEL)
    publish()
    ui.click("^Check Now$", 25)
    update_one = button("Update", PANEL)
    until(lambda: ui.boxes(update_one) or ui.record(PANEL) != previous, 40,
          "no update offered for a changed permission set")
    assert ui.record(PANEL) == previous, "new permissions installed automatically"
    ui.click(update_one)
    until(lambda: ui.boxes(AGREE) or ui.record(PANEL) != previous, 27,
          "no approval question for new permissions")
    assert ui.record(PANEL) == previous, "changed permissions without consent"
    ui.find(AGREE)
    rows = ui.shot("extra-permission")
    labels = [r[0] for r in rows]
    assert PANEL in labels and any("1.2.0 requests these permissions" in n for n in labels)
    assert any("store extension data" in n.lower() for n in labels), "storage not disclosed"
    ui.click("^Cancel$")
    until(lambda: not ui.boxes(AGREE), 10, "new permission prompt remained open")
    ui.shot("extra-declined")
    assert ui.record(PANEL) == previous, "denied permissions changed the record"
    check_installed(ui, PANEL, "1.1.0")


def uninstall(ui):
    mine(ui)
    check_installed(ui, PANEL, "1.1.0")
    ui.click(button("Remove...", PANEL))
    ui.find(button("Remove", PANEL))
    ui.shot("remove-panel-question")
    ui.click(button("Remove", PANEL))
    until(lambda: not ui.record(PANEL), 20, "removed panel still in profile")
    check_installed(ui, PEN, "1.0.0")
    ui.shot("panel-removed")
