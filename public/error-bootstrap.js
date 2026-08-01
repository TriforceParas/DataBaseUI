(function () {
  "use strict";

  var MAX_ERROR_LENGTH = 8192;
  var hasReported = false;

  function formatReason(reason) {
    if (reason instanceof Error) {
      return reason.name + ": " + reason.message + "\n" + (reason.stack || "");
    }
    if (typeof reason === "string") return reason;
    try {
      return JSON.stringify(reason);
    } catch (_) {
      return String(reason);
    }
  }

  function showBootstrapError(message) {
    if (hasReported) return;
    hasReported = true;

    var boundedMessage = message.slice(0, MAX_ERROR_LENGTH);
    console.error("[renderer bootstrap]", boundedMessage);

    var internals = window.__TAURI_INTERNALS__;
    if (internals && typeof internals.invoke === "function") {
      internals.invoke("report_frontend_error", { message: boundedMessage }).catch(
        function (reportError) {
          console.error("Could not report renderer error to the backend", reportError);
        },
      );
    }

    function render() {
      var root = document.getElementById("root");
      if (!root) return;

      // A rejected background task is not a bootstrap failure once React has
      // mounted. Report it without replacing a working interface.
      if (root.childElementCount > 0) return;

      root.innerHTML = "";
      var panel = document.createElement("div");
      panel.setAttribute("role", "alert");
      panel.style.cssText =
        "box-sizing:border-box;margin:32px;padding:24px;max-width:900px;" +
        "border:1px solid #b44a72;border-radius:10px;background:#24151d;" +
        "color:#f7dce7;font:14px/1.5 ui-monospace,SFMono-Regular,monospace;" +
        "white-space:pre-wrap;overflow-wrap:anywhere";
      panel.textContent =
        "The application could not start.\n\n" +
        boundedMessage +
        "\n\nThis error was also written to the terminal when backend reporting was available.";
      root.appendChild(panel);
    }

    if (document.readyState === "loading") {
      window.addEventListener("DOMContentLoaded", render, { once: true });
    } else {
      render();
    }
  }

  window.addEventListener("error", function (event) {
    var location =
      event.filename && event.lineno
        ? "\n" + event.filename + ":" + event.lineno + ":" + event.colno
        : "";
    showBootstrapError(
      (event.message || "Unhandled renderer error") +
        location +
        "\n" +
        formatReason(event.error),
    );
  });

  window.addEventListener("unhandledrejection", function (event) {
    showBootstrapError(
      "Unhandled promise rejection\n" + formatReason(event.reason),
    );
  });
})();
