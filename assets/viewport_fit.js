(function () {
    "use strict";

    // The app and its windows never scroll by gesture. WebView may still scroll
    // a focused input into view while the soft keyboard is open; once the
    // keyboard closes, put every container back to its static origin.
    function resetOrigin() {
        try {
            window.scrollTo(0, 0);
            document.documentElement.scrollTop = 0;
            document.documentElement.scrollLeft = 0;
            if (document.body) {
                document.body.scrollTop = 0;
                document.body.scrollLeft = 0;
            }
            var nodes = document.querySelectorAll(".modal-body, .app, .overlay");
            for (var i = 0; i < nodes.length; i++) {
                if (!nodes[i].classList.contains("history-body") &&
                    !nodes[i].classList.contains("period-holidays-scroll")) {
                    nodes[i].scrollTop = 0;
                    nodes[i].scrollLeft = 0;
                }
            }
        } catch (_) {
            // A purely defensive path: layout remains usable without reset.
        }
    }

    var previousHeight = window.innerHeight;
    var previousViewport = window.visualViewport ? window.visualViewport.height : previousHeight;
    function viewportChanged() {
        var height = window.visualViewport ? window.visualViewport.height : window.innerHeight;
        var grew = height > previousViewport + 40 || window.innerHeight > previousHeight + 40;
        previousHeight = window.innerHeight;
        previousViewport = height;
        if (grew) {
            requestAnimationFrame(resetOrigin);
            window.setTimeout(resetOrigin, 90);
            window.setTimeout(resetOrigin, 240);
        }
    }
    if (window.visualViewport) {
        window.visualViewport.addEventListener("resize", viewportChanged);
    }
    window.addEventListener("resize", viewportChanged);
    document.addEventListener("focusout", function () {
        window.setTimeout(resetOrigin, 80);
        window.setTimeout(resetOrigin, 260);
    });
    document.addEventListener("visibilitychange", function () {
        if (!document.hidden) resetOrigin();
    });
})();
