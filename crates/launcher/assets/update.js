// The Update screen. Polls /api/state and draws what `phase` says; posts the user's
// choices to /api/action. Builds the page with textContent only (names come from files).
(function () {
  "use strict";
  var params = new URLSearchParams(location.search);
  var token = params.get("t") || "";
  // Keep the token out of the address bar and history.
  history.replaceState(null, "", "/");

  var main = document.getElementById("main");
  var choices = { leave_out: [], backup: "stick", backup_folder: "", agree_in_place: false };
  var lastKey = "";
  var sentChoices = false;
  var sending = false;

  function el(tag, cls, text) {
    var e = document.createElement(tag);
    if (cls) e.className = cls;
    if (text !== undefined && text !== null) e.textContent = text;
    return e;
  }
  function bytes(n) {
    if (n === null || n === undefined) return "?";
    var units = [["GB", 1e9], ["MB", 1e6], ["KB", 1e3]];
    for (var i = 0; i < units.length; i++) {
      if (n >= units[i][1]) {
        var v = n / units[i][1];
        return (v >= 10 ? v.toFixed(0) : v.toFixed(1)) + " " + units[i][0];
      }
    }
    return n + " bytes";
  }
  function post(body) {
    sending = true;
    return fetch("/api/action", {
      method: "POST",
      headers: { "content-type": "application/json", "x-prepstick-token": token },
      body: JSON.stringify(body)
    }).finally(function () { sending = false; poll(); });
  }
  function button(cls, text, onclick, disabled) {
    var b = el("button", cls, text);
    b.type = "button";
    b.disabled = !!disabled;
    b.addEventListener("click", onclick);
    return b;
  }
  function panel(stop) {
    var p = el("div", "panel" + (stop ? " stop" : ""));
    ["tl", "tr", "bl", "br"].forEach(function (c) { p.appendChild(el("span", "c " + c)); });
    return p;
  }
  function notice(kind, label, text) {
    var n = el("div", "notice " + kind);
    n.setAttribute("role", kind === "danger" ? "alert" : "status");
    n.appendChild(el("p", "nl", label));
    if (text) n.appendChild(el("p", null, text));
    return n;
  }
  function row(table, k, v) {
    var tr = el("tr");
    tr.appendChild(el("th", null, k));
    tr.appendChild(el("td", null, v));
    table.appendChild(tr);
  }
  function where(loc) {
    return loc === "downloads" ? "in this computer's Downloads folder" : "on the stick";
  }
  function versions(s) {
    var p = panel(false);
    var t = el("table", "data");
    if (s.stick) row(t, "This stick", s.stick.version + (s.stick.date ? " · " + s.stick.date : ""));
    if (s.update) row(t, "Update", s.update.version + (s.update.date ? " · " + s.update.date : ""));
    if (s.file) row(t, "File", s.file.name + " (" + bytes(s.file.bytes) + ", " + where(s.file.location) + ")");
    if (s.free_bytes !== null && s.free_bytes !== undefined) {
      row(t, "Free on the stick", bytes(s.free_bytes) + (s.total_bytes ? " of " + bytes(s.total_bytes) : ""));
    }
    p.appendChild(t);
    return p;
  }
  function progress(s) {
    var p = panel(false);
    var pr = s.progress || {};
    p.appendChild(el("p", "label", pr.label || "Working"));
    var bar = el("div", "bar");
    var fill = el("span");
    var pct = pr.total ? Math.min(100, Math.round((pr.done / pr.total) * 100)) : 0;
    fill.style.width = pct + "%";
    bar.appendChild(fill);
    bar.setAttribute("role", "progressbar");
    bar.setAttribute("aria-valuemin", "0");
    bar.setAttribute("aria-valuemax", "100");
    bar.setAttribute("aria-valuenow", String(pct));
    p.appendChild(bar);
    p.appendChild(el("p", "mono", pct + "%" + (pr.file ? " · " + pr.file : "")));
    p.appendChild(el("p", "muted", "Leave the stick in until this finishes."));
    return p;
  }
  function addonNotices(list, box) {
    (list || []).forEach(function (a) {
      box.appendChild(notice("caution", "Add-on // " + a.title,
        (a.must_replace ? "This add-on must be replaced to keep working. " : "This add-on keeps working until you replace it. ") +
        (a.download ? "Download " + a.download + " from the download page." : "")));
    });
  }
  function sendPlan() {
    sentChoices = true;
    post({ action: "plan", choices: choices });
  }
  function toggle(list, id, on) {
    var i = list.indexOf(id);
    if (on && i < 0) list.push(id);
    if (!on && i >= 0) list.splice(i, 1);
  }

  function drawPlan(s, box) {
    var data = s.plan || {};
    var plan = data.plan || {};
    var room = data.room;
    if (data.choices && !sentChoices) {
      choices = JSON.parse(JSON.stringify(data.choices));
    }
    var caseNo = { enough: 1, after_deleting: 2, not_enough: 3, too_small: 4 }[plan.case];
    var t = el("table", "data");
    row(t, "Files to write", plan.write_files + " (" + bytes(plan.write_bytes) + ")");
    row(t, "Space needed", bytes(plan.need));
    row(t, "Free", bytes(plan.available));
    if (plan.backup_bytes) row(t, "Backup of your chats", bytes(plan.backup_bytes));
    var p = panel(false);
    p.appendChild(t);
    box.appendChild(p);

    if (plan.fs_note) box.appendChild(notice("caution", "Caution // " + plan.fs, plan.fs_note));
    if (plan.fs_blocked_required && plan.fs_blocked_required.length) {
      box.appendChild(notice("danger", "Stop // " + plan.fs,
        "This stick is " + plan.fs + ", which can't hold files over 4 GB (" + plan.fs_blocked_required.join(", ") +
        "). Reformat it as exFAT, then copy Prep Stick back onto it."));
      return false;
    }
    var ready = true;
    if (caseNo === 1) {
      box.appendChild(notice("ok", "Ready // Enough space", "There is room for the update. Prep Stick keeps working until the new files are in place."));
    } else if (caseNo === 2) {
      var n = notice("caution", "Caution // Replaced one at a time",
        "Prep Stick won't start until this finishes. Keep the update file until it's done.");
      var lab = el("label", "choice");
      var cb = el("input");
      cb.type = "checkbox";
      cb.checked = choices.agree_in_place;
      cb.addEventListener("change", function () { choices.agree_in_place = cb.checked; sendPlan(); });
      lab.appendChild(cb);
      lab.appendChild(el("span", "grow", "I understand. Leave the stick in until it's done."));
      n.appendChild(lab);
      box.appendChild(n);
      ready = choices.agree_in_place;
    } else if (caseNo === 4) {
      box.appendChild(notice("danger", "Stop // Stick too small",
        "This version needs a stick of at least " + bytes(plan.min_stick_bytes) + ". Your stick keeps working as it is."));
      return false;
    } else {
      box.appendChild(notice("danger", "Not enough room", "The stick needs " + bytes(plan.missing) + " more free space. Choose what to remove below."));
      ready = false;
    }

    // Optional components can always be left out.
    var opts = plan.optional || [];
    if (opts.length && caseNo !== 1) {
      box.appendChild(el("h2", null, "Leave out"));
      opts.forEach(function (o) {
        var lab = el("label", "choice");
        var cb = el("input");
        cb.type = "checkbox";
        cb.checked = choices.leave_out.indexOf(o.id) >= 0;
        cb.addEventListener("change", function () { toggle(choices.leave_out, o.id, cb.checked); sendPlan(); });
        lab.appendChild(cb);
        var g = el("span", "grow", o.title + (o.fs_blocked ? " (too large for " + plan.fs + ")" : ""));
        lab.appendChild(g);
        lab.appendChild(el("span", "size", bytes(Math.max(o.on_stick_bytes, o.write_bytes))));
        box.appendChild(lab);
      });
      box.appendChild(el("p", "muted", "Leaving one out deletes it from the stick. You can add it again later from its add-on file."));
    }
    opts.forEach(function (o) {
      if (o.fs_blocked && !o.left_out) {
        box.appendChild(notice("caution", "Caution // " + plan.fs, o.title + " can't be stored on " + plan.fs + ". Leave it out."));
        ready = false;
      }
    });

    if (caseNo === 3 && room) {
      if (room.update_file_on_stick) {
        box.appendChild(notice("caution", "Update file",
          "The update file is on the stick. Move it to this computer's Downloads folder to free " + bytes(room.update_file_on_stick) + "."));
      }
      if (room.other && room.other.length) {
        box.appendChild(el("h2", null, "Other files on the stick"));
        box.appendChild(el("p", "muted", "Prep Stick didn't put these here and never deletes them."));
        var ul = el("ul", "plain");
        room.other.forEach(function (f) {
          var li = el("li");
          li.appendChild(el("span", null, f.folder));
          li.appendChild(el("span", "size", bytes(f.bytes)));
          ul.appendChild(li);
        });
        box.appendChild(ul);
        var a = el("div", "actions");
        a.appendChild(button("secondary", "Open the stick", function () { post({ action: "open_stick" }); }));
        box.appendChild(a);
      }
      if (room.backups && room.backups.length) {
        box.appendChild(el("h2", null, "Old backups"));
        room.backups.forEach(function (b) {
          var d = el("div", "choice");
          d.appendChild(el("span", "grow", b.name + (b.newest ? " (newest)" : "")));
          d.appendChild(el("span", "size", bytes(b.bytes)));
          d.appendChild(button("danger", "Delete", function () {
            if (b.newest && !confirm("Delete the newest backup? It is the most recent copy of your chats.")) return;
            post({ action: "delete_backup", name: b.name });
          }));
          box.appendChild(d);
        });
      }
      if (room.photos_bytes || room.documents_bytes) {
        box.appendChild(el("h2", null, "Your photos and documents"));
        box.appendChild(el("p", null, "Chat photos take " + bytes(room.photos_bytes) + " and added documents " + bytes(room.documents_bytes) +
          ". Remove them in Prep Stick if you want to. The update never deletes them."));
      }
    }
    if (caseNo === 3 || plan.backup_is_the_problem || choices.backup !== "stick") {
      box.appendChild(el("h2", null, "Backup of your chats"));
      [["stick", "On the stick"], ["folder", "In a folder on this computer"], ["skip", "No backup"]].forEach(function (opt) {
        var lab = el("label", "choice");
        var r = el("input");
        r.type = "radio";
        r.name = "backup";
        r.checked = choices.backup === opt[0];
        r.addEventListener("change", function () { if (r.checked) { choices.backup = opt[0]; sendPlan(); } });
        lab.appendChild(r);
        lab.appendChild(el("span", "grow", opt[1]));
        box.appendChild(lab);
      });
      if (choices.backup === "folder") {
        var inp = el("input");
        inp.type = "text";
        inp.value = choices.backup_folder;
        inp.setAttribute("aria-label", "Folder for the backup");
        inp.addEventListener("change", function () { choices.backup_folder = inp.value; sendPlan(); });
        box.appendChild(inp);
      }
      if (choices.backup === "skip") {
        box.appendChild(notice("danger", "Warning", "If the update fails, your chats could be lost."));
      }
    }
    return ready && plan.case !== "not_enough";
  }

  // ---- Install screen (the digital edition) ----
  var picked = "";
  function steps(list) {
    var t = el("table", "data steps");
    list.forEach(function (st, i) {
      var tr = el("tr");
      tr.appendChild(el("td", "n", (i < 9 ? "0" : "") + (i + 1)));
      tr.appendChild(el("th", null, st[0]));
      tr.appendChild(el("td", null, st[1]));
      t.appendChild(tr);
    });
    return t;
  }
  function installInfo(s) {
    var p = panel(false);
    var t = el("table", "data");
    if (s.update) row(t, "Prep Stick", s.update.version + (s.update.date ? " · " + s.update.date : ""));
    if (s.file) row(t, "File", s.file.name + " (" + bytes(s.file.bytes) + ")");
    if (s.total_bytes && (s.phase === "drives" || s.phase === "no_keys")) row(t, "Drive needed", "at least " + bytes(s.total_bytes) + ", empty");
    if (s.target) row(t, "Drive", s.target);
    p.appendChild(t);
    return p;
  }
  function drawInstall(s) {
    document.title = "Prep Stick: install";
    main.textContent = "";
    var label = el("p", "label");
    var h1 = el("h1");
    main.appendChild(label);
    main.appendChild(h1);
    var acts = el("div", "actions");
    var back = function () { post({ action: "back" }); };
    switch (s.phase) {
      case "no_keys":
        label.textContent = "Install // Can't read the file";
        h1.textContent = "Make a Prep Stick";
        main.appendChild(installInfo(s));
        main.appendChild(notice("caution", "Caution // Can't read it", s.message));
        acts.appendChild(button("secondary", "Close", function () { post({ action: "quit" }); }));
        main.appendChild(acts);
        break;
      case "moved":
        label.textContent = "Install // Move the files";
        h1.textContent = "Make a Prep Stick";
        main.appendChild(notice("caution", "Caution // Can't see the file", s.message));
        acts.appendChild(button("secondary", "Close", function () { post({ action: "quit" }); }));
        main.appendChild(acts);
        break;
      case "drives":
        label.textContent = "Install // Pick a drive";
        h1.textContent = "Make a Prep Stick";
        main.appendChild(installInfo(s));
        main.appendChild(el("p", null, "Plug in an empty USB drive formatted as exFAT. Prep Stick copies everything it needs onto it from the file. Nothing is sent anywhere."));
        var list = s.drives || [];
        if (!list.some(function (d) { return d.mount === picked && d.ok; })) picked = "";
        if (!list.length) {
          main.appendChild(notice("caution", "No drive found", "Plug in a USB drive, then press Look again."));
        }
        list.forEach(function (d) {
          var lab = el("label", "choice");
          var r = el("input");
          r.type = "radio";
          r.name = "drive";
          r.disabled = !d.ok;
          r.checked = d.ok && picked === d.mount;
          r.addEventListener("change", function () { if (r.checked) { picked = d.mount; lastKey = ""; poll(); } });
          lab.appendChild(r);
          var g = el("span", "grow");
          g.appendChild(el("span", null, d.name));
          g.appendChild(el("span", "mono block", d.mount + " · " + d.fs));
          if (d.message) g.appendChild(el("span", "muted block", d.message));
          if (d.note) g.appendChild(el("span", "muted block", d.note));
          lab.appendChild(g);
          lab.appendChild(el("span", "size", bytes(d.total)));
          main.appendChild(lab);
        });
        acts.appendChild(button("primary", "Use this drive", function () {
          post({ action: "pick", mount: picked });
        }, !picked));
        acts.appendChild(button("secondary", "Look again", function () { post({ action: "refresh" }); }));
        main.appendChild(acts);
        break;
      case "preparing":
      case "running":
        label.textContent = s.phase === "preparing" ? "Install // Checking" : "Install // In progress";
        h1.textContent = s.phase === "preparing" ? "Checking the file" : "Installing";
        main.appendChild(installInfo(s));
        var pp = progress(s);
        main.appendChild(pp);
        break;
      case "ready":
        label.textContent = "Install // Ready";
        h1.textContent = "Install Prep Stick";
        main.appendChild(installInfo(s));
        if (s.message) main.appendChild(notice("danger", "Stop // Not done", s.message));
        var data = s.plan || {};
        var plan = data.plan || {};
        if (data.choices && !sentChoices) choices = JSON.parse(JSON.stringify(data.choices));
        var t = el("table", "data");
        row(t, "Files to write", plan.write_files + " (" + bytes(plan.write_bytes) + ")");
        row(t, "Space needed", bytes(plan.need));
        row(t, "Free on the drive", bytes(plan.available));
        var p = panel(false);
        p.appendChild(t);
        main.appendChild(p);
        if (plan.fs_note) main.appendChild(notice("caution", "Caution // " + plan.fs, plan.fs_note));
        var ok = plan.case === "enough";
        if (plan.case === "too_small") {
          main.appendChild(notice("danger", "Stop // Drive too small",
            "This version of Prep Stick needs a drive of at least " + bytes(plan.min_stick_bytes) + "."));
        } else if (!ok) {
          main.appendChild(notice("danger", "Not enough room",
            "The drive needs " + bytes(plan.missing) + " more free space. Leave out a part below, or use a larger drive."));
        } else {
          main.appendChild(notice("ok", "Ready // Enough space", "Everything fits. Leave the drive in until the install finishes."));
        }
        var opts = plan.optional || [];
        if (opts.length && (!ok || choices.leave_out.length)) {
          main.appendChild(el("h2", null, "Leave out"));
          opts.forEach(function (o) {
            var lab = el("label", "choice");
            var cb = el("input");
            cb.type = "checkbox";
            cb.checked = choices.leave_out.indexOf(o.id) >= 0;
            cb.addEventListener("change", function () { toggle(choices.leave_out, o.id, cb.checked); sendPlan(); });
            lab.appendChild(cb);
            lab.appendChild(el("span", "grow", o.title));
            lab.appendChild(el("span", "size", bytes(o.write_bytes)));
            main.appendChild(lab);
          });
          main.appendChild(el("p", "muted", "You can add a part you left out later from its add-on file."));
        }
        acts.appendChild(button("primary", ok ? "Install" : (plan.missing ? "Need " + bytes(plan.missing) + " more" : "Install"), function () {
          post({ action: "update", choices: choices });
        }, !ok));
        acts.appendChild(button("secondary", "Back", back));
        main.appendChild(acts);
        break;
      case "done":
        label.textContent = "Install // Done";
        h1.textContent = "Prep Stick is ready";
        main.appendChild(notice("ok", "Done", "Prep Stick " + (s.update ? s.update.version : "") + " is on " + (s.target || "the drive") + "."));
        main.appendChild(el("h2", null, "Start it"));
        main.appendChild(steps([
          ["Eject", "Eject the drive from this computer before you pull it out."],
          ["Plug in", "Plug it into any computer and open it."],
          ["Start", "Double-click Start Prep Stick.exe on Windows, Prep Stick.app on a Mac, or start-linux.sh on Linux."]
        ]));
        main.appendChild(el("p", "muted", "The file you downloaded stays on this computer. You can use it again to make another stick."));
        acts.appendChild(button("primary", "Done", function () { post({ action: "quit" }); }));
        acts.appendChild(button("secondary", "Open the drive", function () { post({ action: "open_stick" }); }));
        acts.appendChild(button("secondary", "Make another", back));
        main.appendChild(acts);
        break;
      case "closed":
        label.textContent = "Install // Closed";
        h1.textContent = "All done";
        main.appendChild(el("p", null, "You can close this page."));
        break;
      case "failed":
      default:
        label.textContent = "Install // Stopped";
        h1.textContent = "Install stopped";
        var sp = panel(true);
        sp.appendChild(el("p", null, s.message || "The install stopped."));
        main.appendChild(sp);
        acts.appendChild(button("primary", "Back to drives", back));
        main.appendChild(acts);
    }
  }

  function draw(s) {
    if (s.screen === "install") { drawInstall(s); return; }
    main.textContent = "";
    var label = el("p", "label");
    var h1 = el("h1");
    main.appendChild(label);
    main.appendChild(h1);
    var kind = s.file ? s.file.kind : "update";
    var verb = kind === "repair" ? "Repair" : kind === "install" ? "Install" : kind === "addon" ? "Add" : "Update";
    var acts = el("div", "actions");
    var start = function () { post({ action: "not_now" }); };

    switch (s.phase) {
      case "offer":
        label.textContent = kind === "addon" ? "Add-on // Found" : "Update // Found";
        h1.textContent = kind === "repair" ? "Repair this stick" : kind === "addon" ? "Add-on ready" : "Update ready";
        main.appendChild(versions(s));
        main.appendChild(el("p", null, kind === "repair"
          ? "This update is the stick's own version. Repair checks every file and rewrites any that are damaged. Your chats, notes and settings are kept."
          : kind === "addon"
            ? "This file adds to what is on the stick, or replaces an older copy of the same add-on. Your chats, notes and settings are kept, and a backup is made first."
            : "The update brings this stick to the new version. Your chats, notes and settings are kept, and a backup is made first."));
        addonNotices(s.addons_out_of_date, main);
        acts.appendChild(button("primary", verb, function () { post({ action: "update" }); }));
        acts.appendChild(button("secondary", "Not now", start));
        main.appendChild(acts);
        break;
      case "addons":
        label.textContent = "Add-ons // Out of date";
        h1.textContent = "Add-ons to replace";
        main.appendChild(versions(s));
        main.appendChild(el("p", null, "This stick has add-ons from an earlier version. Put the new add-on file in this computer's Downloads folder or on the stick, then start Prep Stick again."));
        addonNotices(s.addons_out_of_date, main);
        acts.appendChild(button("primary", "Start Prep Stick", start));
        main.appendChild(acts);
        break;
      case "no_keys":
        label.textContent = "Update // Found";
        h1.textContent = "Update found";
        main.appendChild(versions(s));
        main.appendChild(notice("caution", "Caution // Can't read it", s.message));
        acts.appendChild(button("primary", "Start Prep Stick", start));
        main.appendChild(acts);
        break;
      case "handing_off":
        label.textContent = "Update // Starting";
        h1.textContent = "Opening the update";
        main.appendChild(el("p", null, "Checking the update file. This takes a moment."));
        break;
      case "preparing":
      case "running":
        label.textContent = s.phase === "preparing" ? "Update // Checking" : "Update // In progress";
        h1.textContent = s.phase === "preparing" ? "Checking" : verb + " in progress";
        main.appendChild(versions(s));
        main.appendChild(progress(s));
        break;
      case "ready":
        label.textContent = "Update // Ready";
        h1.textContent = kind === "repair" ? "Repair this stick" : kind === "install" ? "Install Prep Stick" : kind === "addon" ? "Add to this stick" : "Update ready";
        main.appendChild(versions(s));
        if (s.message) main.appendChild(notice("danger", "Stop // Not done", s.message));
        var box = el("div");
        var ok = drawPlan(s, box);
        main.appendChild(box);
        var missing = s.plan && s.plan.plan && s.plan.plan.missing;
        acts.appendChild(button("primary", ok ? verb : (missing ? "Need " + bytes(missing) + " more" : verb), function () {
          post({ action: "update", choices: choices });
        }, !ok));
        if (s.can_start) acts.appendChild(button("secondary", "Not now", start));
        main.appendChild(acts);
        break;
      case "done":
        label.textContent = "Update // Done";
        h1.textContent = kind === "addon" ? "Add-on added" : "Up to date";
        main.appendChild(notice("ok", "Done", kind === "addon"
          ? "The add-on is on the stick."
          : "Prep Stick is up to date (" + (s.update ? s.update.version : "") + ")."));
        var o = s.outcome || {};
        if (s.file && s.file.location === "downloads") {
          main.appendChild(el("p", "muted", "The update file stays in this computer's Downloads folder. You can delete it."));
        } else if (o.deleted_update_file) {
          main.appendChild(el("p", "muted", "The update file was deleted from the stick."));
        }
        addonNotices(o.addons_out_of_date, main);
        main.appendChild(el("p", null, "Starting Prep Stick."));
        break;
      case "starting":
        label.textContent = "Prep Stick // Starting";
        h1.textContent = "Starting Prep Stick";
        main.appendChild(el("p", null, "This takes a moment. This page opens Prep Stick when it is ready."));
        break;
      case "failed":
      default:
        label.textContent = "Update // Stopped";
        h1.textContent = "Update stopped";
        var p = panel(true);
        p.appendChild(el("p", null, s.message || "The update stopped."));
        main.appendChild(p);
        if (s.can_retry) acts.appendChild(button("primary", "Try again", function () { post({ action: "update", choices: choices }); }));
        if (s.can_start) acts.appendChild(button("secondary", "Start Prep Stick", start));
        main.appendChild(acts);
    }
  }

  function poll() {
    fetch("/api/state", { headers: { "x-prepstick-token": token } })
      .then(function (r) { return r.ok ? r.json() : null; })
      .then(function (s) {
        if (!s) return;
        if (s.next_url) { location.replace(s.next_url); return; }
        var key = JSON.stringify(s);
        // Do not redraw while the user is typing a folder name.
        var typing = document.activeElement && document.activeElement.tagName === "INPUT" && document.activeElement.type === "text";
        if (key !== lastKey && !typing && !sending) {
          lastKey = key;
          draw(s);
        }
      })
      .catch(function () {});
  }
  poll();
  setInterval(poll, 700);
})();
