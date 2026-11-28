const q = matchMedia("(min-width: 701px)");

export const wide = $state({ on: q.matches });

q.addEventListener("change", () => (wide.on = q.matches));
