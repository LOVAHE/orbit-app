export async function followLines(path, body, signal, onLine) {
  const r = await fetch("/api" + path, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(body), credentials: "same-origin", signal });
  if (!r.ok) throw new Error((await r.json().catch(() => ({}))).error || "error");
  const reader = r.body.getReader();
  const text = new TextDecoder();
  let rest = "";
  try {
    for (;;) {
      const { value, done } = await reader.read();
      rest += text.decode(value || new Uint8Array(), { stream: !done });
      const parts = rest.split("\n");
      rest = parts.pop();
      for (const line of parts) if (line && line !== "{}") onLine(JSON.parse(line));
      if (done) break;
    }
  } finally {
    reader.cancel().catch(() => {});
  }
}
