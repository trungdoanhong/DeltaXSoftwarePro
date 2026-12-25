// Esc is STOP in every plugin page, also one written without the SDK. The app puts this into the
// page itself (`with_esc_stop` in crates/deltax-core/src/plugins.rs); here it is for the pages the
// browser preview shows. OWNER: plugins.
export const ESC_STOP = `<script>addEventListener("keydown",(e)=>{if(e.key==="Escape")parent.postMessage({dx:"plugin/1",id:0,method:"app.stop"},"*")},true)</script>`;

/** `page` with the stop key before anything of its own, after the doctype. */
export function withEscStop(page: string): string {
  const doctype = /^\s*<!doctype[^>]*>/i.exec(page)?.[0] ?? "";
  return doctype + ESC_STOP + page.slice(doctype.length);
}
