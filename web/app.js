(() => {
  const $ = (selector) => document.querySelector(selector);
  const titleMap = {
    overview: ["Good evening, Admin", "Here’s what’s happening across your business today."],
    sales: ["Sales & POS", "Orders, checkout activity and payment status · illustrative preview."],
    inventory: ["Inventory", "Stock visibility, low-stock alerts and warehouse operations."],
    procurement: ["Procurement", "Purchase orders, supplier activity and goods receiving."],
    finance: ["Finance", "Cash position, receivables and accounting overview."],
    customers: ["Customers", "Customer directory and account activity."],
    reports: ["Reports", "Operational and financial reporting workspace."],
    settings: ["Workspace settings", "Preview configuration and integration status."]
  };
  const toast = (message) => {
    const el = $("#toast");
    el.textContent = message;
    el.classList.add("show");
    window.clearTimeout(toast.timer);
    toast.timer = window.setTimeout(() => el.classList.remove("show"), 2600);
  };
  const navigate = (view) => {
    const copy = titleMap[view] || titleMap.overview;
    $("#page-title").textContent = copy[0];
    $("#page-subtitle").textContent = copy[1];
    $("#crumb").textContent = copy[0];
    document.querySelectorAll(".nav-item").forEach((item) => item.classList.toggle("active", item.dataset.view === view));
    setSidebar(false, true);
  };
  document.querySelectorAll("[data-view]").forEach((item) => item.addEventListener("click", () => navigate(item.dataset.view)));
  document.querySelectorAll("[data-view-link]").forEach((item) => item.addEventListener("click", () => navigate(item.dataset.viewLink)));
  document.querySelectorAll("[data-action]").forEach((item) => item.addEventListener("click", () => toast(item.dataset.action + " is a UI preview action; API workflow integration is not enabled yet.")));
  $("#quick-action").addEventListener("click", () => toast("Choose a workflow from Quick actions. This preview does not create business records."));
  const sidebar = $("#sidebar");
  const menuButton = $("#menu");
  const isMobile = () => window.matchMedia("(max-width: 800px)").matches;
  const setSidebar = (open, restoreFocus = false) => {
    sidebar.classList.toggle("open", open);
    sidebar.inert = !open && isMobile();
    if (!open && restoreFocus && isMobile()) menuButton.focus();
  };
  setSidebar(false);
  window.addEventListener("resize", () => setSidebar(sidebar.classList.contains("open")));
  menuButton.addEventListener("click", () => setSidebar(!sidebar.classList.contains("open"), true));
  $("#refresh").addEventListener("click", checkApi);
  $("#period").addEventListener("change", (event) => toast("Chart period selected: " + event.target.value + ". Demo series remains illustrative."));
  $("#search").addEventListener("input", (event) => {
    const term = event.target.value.trim().toLowerCase();
    document.querySelectorAll("#transactions tr").forEach((row) => row.hidden = term.length > 0 && !row.textContent.toLowerCase().includes(term));
  });
  let probeGeneration = 0;
  async function checkApi() {
    const generation = ++probeGeneration;
    const state = $("#api-state");
    state.className = "api-state";
    state.innerHTML = "<i></i> Checking API…";
    const base = (new URLSearchParams(location.search).get("api") || location.origin).replace(/\/$/, "");
    try {
      const response = await fetch(base + "/health/ready", { headers: { Accept: "application/json" }, signal: AbortSignal.timeout(3500) });
      if (!response.ok) throw new Error("HTTP " + response.status);
      const body = await response.json();
      if (body.status !== "ready") throw new Error("API not ready");
      if (generation !== probeGeneration) return;
      state.classList.add("ok");
      state.innerHTML = "<i></i> Rust API ready";
      toast("Rust API and PostgreSQL readiness check passed.");
    } catch (error) {
      if (generation !== probeGeneration) return;
      state.classList.add("fail");
      state.innerHTML = "<i></i> API unavailable";
      toast("API check failed: " + error.message + ". Start the Rust API and PostgreSQL, then refresh.");
    }
  }
  checkApi();
})();