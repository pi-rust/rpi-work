(function (input) {
    if (input.kind === "scroll") {
        window.scrollBy({left: input.dx, top: input.dy, behavior: "instant"});
        return true;
    }
    // WebView zoom can make the CSS viewport differ from its native bounds.
    const x = input.x * window.innerWidth / input.width;
    const y = input.y * window.innerHeight / input.height;
    let target = document.elementFromPoint(x, y);
    while (target?.shadowRoot) {
        const child = target.shadowRoot.elementFromPoint(x, y);
        if (!child || child === target) break;
        target = child;
    }
    if (!target || target.closest("iframe, frame, :disabled, [inert]")) return false;
    const event = {clientX: x, clientY: y, button: 0, bubbles: true, cancelable: true, composed: true, view: window};
    target.dispatchEvent(new PointerEvent("pointerdown", {...event, buttons: 1, pointerType: "mouse", isPrimary: true}));
    if (target.dispatchEvent(new MouseEvent("mousedown", {...event, buttons: 1}))) {
        target.closest("a[href], button, input, select, textarea, [tabindex], [contenteditable]")?.focus({preventScroll: true});
    }
    target.dispatchEvent(new PointerEvent("pointerup", {...event, pointerType: "mouse", isPrimary: true}));
    target.dispatchEvent(new MouseEvent("mouseup", event));
    target.dispatchEvent(new MouseEvent("click", {...event, detail: 1}));
    return true;
})
