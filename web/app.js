(() => {
  const $ = (selector) => document.querySelector(selector);
  const authScreenIds = ["overview", "sales", "pos", "procurement", "finance", "treasury", "inventory", "manufacturing", "people", "customers", "integrations", "reports", "settings", "ai"];
  const syncAuthState = (text) => {
    authStateLabel = text;
    authScreenIds.forEach((screen) => {
      const el = $("#" + screen + "-auth-state");
      if (!el) return;
      el.textContent = text;
      el.className = text === "Not connected" ? "auth-state" : "auth-state connected";
    });
    syncLoginButtons();
  };
  let accessToken = "";
  let sessionGeneration = 0;
  let authStateLabel = "Not connected";
  let oidcConfig = null;
  let oidcDiscovery = null;
  let pendingOidcLogin = null;
  const OIDC_ERROR_MESSAGE = "Sign-in could not be completed. Please try again.";
  let purchaseOrderLineRequest = 0;
  let purchaseOrderCache = [];
  let salesOrderCache = [];
  let inventoryItemCache = [];
  let salesShipmentCache = [];
  let goodsReceiptCache = [];
  const titleMap = {
    overview: ["Good evening, Admin", "Live tenant summary composed from authenticated read APIs."],
    sales: ["Sales & Fulfillment", "Customers, sales orders and warehouse shipments · connected ERP workflow."],
    pos: ["POS & Cashier", "Registers, cashier sessions and cash sales · connected ERP workflow."],
    inventory: ["Inventory", "Stock visibility, low-stock alerts and warehouse operations."],
    manufacturing: ["Manufacturing", "Bills of material and production work orders · connected ERP workflow."],
    people: ["People", "Employee directory and attendance records · connected ERP workflow."],
    procurement: ["Procurement", "Purchase orders, supplier activity and goods receiving."],
    finance: ["Finance", "Invoices, settlements and ledger posting · authenticated accounting workflows."],
    treasury: ["Treasury", "Bank accounts, statements and reconciliation · authenticated treasury workflows."],
    ai: ["AI Agent", "Controlled ERP assistant · tenant-scoped read-only context and review-only proposals."],
    customers: ["Customers", "Customer directory and account activity."],
    integrations: ["Integrations", "Unpublished outbox events and delivery diagnostics · read-only monitor."],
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
    document.title = copy[0] + " — ARIMA";
    document.querySelectorAll(".nav-item").forEach((item) => item.classList.toggle("active", item.dataset.view === view));
    const activeScreen = ["overview", "procurement", "sales", "pos", "finance", "treasury", "ai", "inventory", "manufacturing", "people", "customers", "integrations", "reports", "settings"].includes(view) ? view + "-view" : null;
    const viewIds = ["overview-view", "procurement-view", "sales-view", "pos-view", "finance-view", "treasury-view", "ai-view", "inventory-view", "manufacturing-view", "people-view", "customers-view", "integrations-view", "reports-view", "settings-view"];
    document.querySelectorAll(".content > *").forEach((child) => {
      if (viewIds.includes(child.id)) child.hidden = child.id !== activeScreen;
      else if (child.classList.contains("page-heading") || child.classList.contains("preview-notice") || child.tagName === "FOOTER") child.hidden = view !== "overview";
      else child.hidden = activeScreen !== null;
    });
    $("#sidebar").classList.remove("open");
    if (view === "overview" && accessToken) void refreshOverview();
    if (view === "sales" && accessToken) void refreshSales();
    if (view === "pos" && accessToken) void refreshPos();
    if (view === "procurement" && accessToken) void refreshProcurement();
    if (view === "finance" && accessToken) void refreshFinance();
    if (view === "treasury" && accessToken) void refreshTreasury();
    if (view === "inventory" && accessToken) void refreshInventory();
    if (view === "manufacturing" && accessToken) void refreshManufacturing();
    if (view === "people" && accessToken) void refreshPeople();
    if (view === "customers" && accessToken) void refreshCustomers();
    if (view === "integrations" && accessToken) void refreshIntegrations();
    if (view === "reports" && accessToken) void refreshReports();
    if (view === "settings" && accessToken) void refreshSettings();
    if (view === "ai") {
      syncAuthState(authStateLabel);
      if (accessToken) void refreshAi();
    }
  };
  document.querySelectorAll("[data-view]").forEach((item) => item.addEventListener("click", () => navigate(item.dataset.view)));
  document.querySelectorAll("[data-view-link]").forEach((item) => item.addEventListener("click", () => navigate(item.dataset.viewLink)));
  $("#quick-action").addEventListener("click", () => navigate("sales"));
  $("#menu").addEventListener("click", () => $("#sidebar").classList.toggle("open"));
  $("#refresh").addEventListener("click", () => { void checkApi(); if (accessToken) void refreshOverview(); });
  $("#search").addEventListener("input", (event) => {
    const term = event.target.value.trim().toLowerCase();
    document.querySelectorAll("#transactions tr").forEach((row) => row.hidden = term.length > 0 && !row.textContent.toLowerCase().includes(term));
  });
  async function checkApi() {
    const state = $("#api-state");
    state.className = "api-state";
    state.innerHTML = "<i></i> Checking API…";
    const base = (new URLSearchParams(location.search).get("api") || location.origin).replace(/\/$/, "");
    try {
      const response = await fetch(base + "/health/ready", { headers: { Accept: "application/json" }, signal: AbortSignal.timeout(3500) });
      if (!response.ok) throw new Error("HTTP " + response.status);
      const body = await response.json();
      if (body.status !== "ready") throw new Error("API not ready");
      state.classList.add("ok");
      state.innerHTML = "<i></i> Rust API ready";
      toast("Rust API and PostgreSQL readiness check passed.");
    } catch (error) {
      state.classList.add("fail");
      state.innerHTML = "<i></i> API unavailable";
      toast("API check failed: " + error.message + ". Start the Rust API and PostgreSQL, then refresh.");
    }
  }

  const decimalParts = (value) => {
    const match = String(value).match(/^(\d+)(?:\.(\d+))?$/);
    if (!match) throw new Error("Invalid decimal quantity returned by API.");
    return { whole: match[1], fraction: match[2] || "" };
  };
  const compareDecimals = (left, right) => {
    const a = decimalParts(left), b = decimalParts(right), scale = Math.max(a.fraction.length, b.fraction.length);
    const av = BigInt(a.whole + a.fraction.padEnd(scale, "0"));
    const bv = BigInt(b.whole + b.fraction.padEnd(scale, "0"));
    return av < bv ? -1 : av > bv ? 1 : 0;
  };
  const addDecimals = (left, right) => {
    const a = decimalParts(left), b = decimalParts(right), scale = Math.max(a.fraction.length, b.fraction.length);
    const sum = BigInt(a.whole + a.fraction.padEnd(scale, "0")) + BigInt(b.whole + b.fraction.padEnd(scale, "0"));
    const digits = sum.toString().padStart(scale + 1, "0");
    if (!scale) return digits;
    const whole = digits.slice(0, -scale) || "0";
    const fraction = digits.slice(-scale).replace(/0+$/, "");
    return fraction ? whole + "." + fraction : whole;
  };
  const subtractDecimals = (left, right) => {
    const a = decimalParts(left), b = decimalParts(right), scale = Math.max(a.fraction.length, b.fraction.length);
    const av = BigInt(a.whole + a.fraction.padEnd(scale, "0"));
    const bv = BigInt(b.whole + b.fraction.padEnd(scale, "0"));
    const difference = av - bv;
    const digits = difference.toString().padStart(scale + 1, "0");
    if (!scale) return digits;
    const whole = digits.slice(0, -scale) || "0";
    const fraction = digits.slice(-scale).replace(/0+$/, "");
    return fraction ? whole + "." + fraction : whole;
  };
  const escapeHtml = (value) => String(value ?? "").replace(/[&<>"']/g, (char) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[char]);
  const apiBase = () => location.origin;
  const idempotencyKey = () => (crypto.randomUUID ? crypto.randomUUID() : "arima-" + Date.now() + "-" + Math.random().toString(36).slice(2));
  const salesMessage = (message, kind = "info") => {
    const el = $("#sales-message");
    el.textContent = message;
    el.className = "procurement-message " + kind;
  };
  const overviewMessage = (message, kind = "info") => {
    const el = $("#overview-message");
    el.textContent = message;
    el.className = "procurement-message " + kind;
  };
  const overviewMetric = (key, valueHtml, note) => {
    $("#overview-" + key).innerHTML = valueHtml;
    $("#overview-" + key + "-note").textContent = note;
  };
  const resetOverview = () => {
    ["revenue", "orders", "stock", "receivables"].forEach((key) => overviewMetric(key, "—", "Connect to load"));
    $("#overview-income").innerHTML = '<tr><td colspan="4" class="empty-cell">Connect to load the income statement.</td></tr>';
    $("#overview-aging").innerHTML = '<tr><td colspan="5" class="empty-cell">Connect to load aging summaries.</td></tr>';
    $("#transactions").innerHTML = '<tr><td colspan="6" class="empty-cell">Connect to load recent transactions.</td></tr>';
    $("#overview-alerts").innerHTML = '<div class="alert-row"><div><b>Not connected</b><small>Connect to evaluate tenant inventory thresholds.</small></div></div>';
    ["#overview-income-note", "#overview-aging-note", "#overview-transactions-note"].forEach((selector) => { $(selector).textContent = ""; });
  };
  const procurementMessage = (message, kind = "info") => {
    const el = $("#procurement-message");
    el.textContent = message;
    el.className = "procurement-message " + kind;
  };
  const financeMessage = (message, kind = "info") => {
    const el = $("#finance-message");
    el.textContent = message;
    el.className = "procurement-message " + kind;
  };
  const inventoryMessage = (message, kind = "info") => {
    const el = $("#inventory-message");
    el.textContent = message;
    el.className = "procurement-message " + kind;
  };
  const treasuryMessage = (message, kind = "info") => {
    const el = $("#treasury-message");
    el.textContent = message;
    el.className = "procurement-message " + kind;
  };
  const integrationsMessage = (message, kind = "info") => {
    const el = $("#integrations-message");
    el.textContent = message;
    el.className = "procurement-message " + kind;
  };
  const customersMessage = (message, kind = "info") => {
    const el = $("#customers-message");
    el.textContent = message;
    el.className = "procurement-message " + kind;
  };
  const reportsMessage = (message, kind = "info") => {
    const el = $("#reports-message");
    el.textContent = message;
    el.className = "procurement-message " + kind;
  };
  const settingsMessage = (message, kind = "info") => {
    const el = $("#settings-message");
    el.textContent = message;
    el.className = "procurement-message " + kind;
  };
  const posMessage = (message, kind = "info") => {
    const el = $("#pos-message");
    el.textContent = message;
    el.className = "procurement-message " + kind;
  };
  const manufacturingMessage = (message, kind = "info") => {
    const el = $("#manufacturing-message");
    el.textContent = message;
    el.className = "procurement-message " + kind;
  };
  const peopleMessage = (message, kind = "info") => {
    const el = $("#people-message");
    el.textContent = message;
    el.className = "procurement-message " + kind;
  };
  const requestKeyFor = (form, body, operation = "") => {
    const signature = JSON.stringify({ operation, body });
    if (form.dataset.requestSignature !== signature) {
      form.dataset.requestSignature = signature;
      form.dataset.requestKey = idempotencyKey();
    }
    return form.dataset.requestKey;
  };
  const clearRequestKey = (form) => {
    delete form.dataset.requestSignature;
    delete form.dataset.requestKey;
  };
  const optionalFormText = (form, name) => String(form.get(name) || "").trim() || null;
  const bindMutationForm = (selector, message, endpoint, buildBody, refresh, successText) => {
    $(selector).addEventListener("submit", async (event) => {
      event.preventDefault();
      const formElement = event.currentTarget;
      const submit = formElement.querySelector('[type="submit"]');
      const form = new FormData(formElement);
      const body = buildBody(form);
      submit.disabled = true;
      try {
        const result = await procurementRequest(endpoint, { method: "POST", mutate: true, body, idempotencyKey: requestKeyFor(formElement, body) });
        clearRequestKey(formElement);
        formElement.reset();
        message(successText(result), "success");
        await refresh();
      } catch (error) { message(error.message, "error"); }
      finally { submit.disabled = false; }
    });
  };
  const clearAiSession = (message = "Session disconnected. AI records are cleared from this page.") => {
    $("#ai-auth-state").textContent = "Not connected";
    $("#ai-auth-state").className = "auth-state";
    $("#ai-agent-runs").innerHTML = '<tr><td colspan="5" class="empty-cell">Connect to load AI run history.</td></tr>';
    $("#ai-agent-result").textContent = "No AI run yet.";
    $("#ai-agent-message").textContent = message;
    $("#ai-agent-message").className = "procurement-message";
    $("#ai-agent-form").reset();
    clearRequestKey($("#ai-agent-form"));
  };
  // --- Browser OIDC sign-in (Authorization Code + PKCE, in-memory only) ---
  // The access token, PKCE verifier, and state live only in the module
  // variables above. The sign-in popup keeps the opener tab (holding the
  // verifier) alive across the provider round-trip; the opener polls the
  // popup back to this origin, verifies state, and exchanges the code.
  // Nothing sensitive is written to any browser storage or logged.
  function clearTokenInputs() {
    authScreenIds.forEach((screen) => {
      const el = $("#" + screen + "-token");
      if (el) el.value = "";
    });
  }
  function syncLoginButtons() {
    const hasConfig = Boolean(oidcConfig);
    document.querySelectorAll("[data-oidc-login]").forEach((button) => {
      button.hidden = !hasConfig || Boolean(accessToken);
    });
    document.querySelectorAll("[data-oidc-logout]").forEach((button) => {
      button.hidden = !accessToken;
    });
  }
  const oidcRedirectUri = () => location.origin + "/app/";
  const base64UrlEncode = (bytes) => {
    let binary = "";
    bytes.forEach((byte) => { binary += String.fromCharCode(byte); });
    return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
  };
  const randomBase64Url = (byteLength) => {
    const bytes = new Uint8Array(byteLength);
    crypto.getRandomValues(bytes);
    return base64UrlEncode(bytes);
  };
  const isSafeOidcEndpoint = (value) => {
    if (typeof value !== "string" || !value) return false;
    try {
      const url = new URL(value);
      return url.protocol === "https:" || (url.protocol === "http:" && (url.hostname === "localhost" || url.hostname === "127.0.0.1" || url.hostname.includes("::1")));
    } catch {
      return false;
    }
  };
  async function loadOidcConfig() {
    try {
      const response = await fetch(apiBase() + "/app/config.json", { headers: { Accept: "application/json" }, signal: AbortSignal.timeout(5000) });
      if (!response.ok) return;
      const config = await response.json();
      if (typeof config.issuer === "string" && config.issuer.trim() && typeof config.client_id === "string" && config.client_id.trim()) {
        oidcConfig = { issuer: config.issuer.trim(), client_id: config.client_id.trim() };
        syncLoginButtons();
      }
    } catch {
      // No public OIDC configuration: sign-in buttons stay hidden and the
      // paste-token connection below remains the fallback, unchanged.
    }
  }
  async function fetchOidcDiscovery() {
    if (oidcDiscovery) return oidcDiscovery;
    const issuer = oidcConfig.issuer.replace(/\/+$/, "");
    const response = await fetch(issuer + "/.well-known/openid-configuration", { headers: { Accept: "application/json" }, signal: AbortSignal.timeout(8000) });
    if (!response.ok) throw new Error("discovery unavailable");
    const doc = await response.json();
    if (!isSafeOidcEndpoint(doc.authorization_endpoint) || !isSafeOidcEndpoint(doc.token_endpoint)) {
      throw new Error("discovery unavailable");
    }
    oidcDiscovery = { authorization_endpoint: doc.authorization_endpoint, token_endpoint: doc.token_endpoint };
    return oidcDiscovery;
  }
  async function pkceChallenge(verifier) {
    const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(verifier));
    return base64UrlEncode(new Uint8Array(digest));
  }
  function showOidcError() {
    toast(OIDC_ERROR_MESSAGE);
  }
  function closePendingPopup(pending) {
    try {
      if (pending.popup && !pending.popup.closed) pending.popup.close();
    } catch {
      // Best effort only; the popup may be mid-navigation cross-origin.
    }
  }
  function failPendingOidcLogin(pending) {
    if (!pending || pending.completed || pendingOidcLogin !== pending) return;
    pending.completed = true;
    window.clearInterval(pending.timer);
    window.clearTimeout(pending.timeoutTimer);
    pendingOidcLogin = null;
    closePendingPopup(pending);
    showOidcError();
  }
  function refreshActiveView() {
    if (!accessToken) return;
    const active = document.querySelector(".nav-item.active");
    if (active && active.dataset.view) navigate(active.dataset.view);
  }
  async function completeOidcCallback(pending, callback) {
    if (!pending || pending.completed || pendingOidcLogin !== pending) return;
    pending.completed = true;
    window.clearInterval(pending.timer);
    window.clearTimeout(pending.timeoutTimer);
    pendingOidcLogin = null;
    closePendingPopup(pending);
    const expectedState = pending.state;
    const verifier = pending.verifier;
    const tokenEndpoint = pending.tokenEndpoint;
    if (callback.error || !callback.code || !callback.state || callback.state !== expectedState || !verifier || !tokenEndpoint) {
      showOidcError();
      return;
    }
    let candidate = "";
    try {
      const body = new URLSearchParams({
        grant_type: "authorization_code",
        code: callback.code,
        redirect_uri: oidcRedirectUri(),
        client_id: oidcConfig.client_id,
        code_verifier: verifier
      });
      const response = await fetch(tokenEndpoint, {
        method: "POST",
        headers: { Accept: "application/json", "Content-Type": "application/x-www-form-urlencoded" },
        body: body.toString(),
        signal: AbortSignal.timeout(12000)
      });
      const tokenResponse = await response.json().catch(() => ({}));
      if (!response.ok || typeof tokenResponse.access_token !== "string" || !tokenResponse.access_token.trim()) {
        throw new Error("token exchange failed");
      }
      // Same establishment path as paste-token connect: clear any previous
      // tenant data first, then verify the token against /me. Tenant and
      // permissions are derived server-side; the browser never chooses them.
      $("#procurement-disconnect").click();
      const generation = ++sessionGeneration;
      candidate = tokenResponse.access_token;
      accessToken = candidate;
      const me = await procurementRequest("/me");
      if (generation !== sessionGeneration || accessToken !== candidate) return;
      syncAuthState("Connected · " + String(me.user_id).slice(0, 8));
      clearTokenInputs();
      toast("Signed in.");
      refreshActiveView();
    } catch {
      if (candidate && accessToken === candidate) accessToken = "";
      if (!accessToken) {
        clearTokenInputs();
        syncAuthState("Not connected");
        clearAiSession();
      }
      showOidcError();
    }
  }
  function startOidcPolling(pending) {
    pending.timer = window.setInterval(() => {
      if (pendingOidcLogin !== pending || pending.completed) return;
      if (pending.popup.closed) {
        // Grace period: a callback hand-off message may still be in
        // flight to this tab when the popup closes itself.
        const now = Date.now();
        if (!pending.closedSince) pending.closedSince = now;
        else if (now - pending.closedSince > 2000) failPendingOidcLogin(pending);
        return;
      }
      pending.closedSince = 0;
      let href = "";
      try {
        href = pending.popup.location.href;
      } catch {
        return;
      }
      if (!href || !href.startsWith(oidcRedirectUri())) return;
      let params = null;
      try {
        params = new URL(href).searchParams;
      } catch {
        return;
      }
      if (!params.has("code") && !params.has("error")) return;
      void completeOidcCallback(pending, { code: params.get("code"), state: params.get("state"), error: params.get("error") });
    }, 500);
    pending.timeoutTimer = window.setTimeout(() => failPendingOidcLogin(pending), 5 * 60 * 1000);
  }
  async function startOidcLogin() {
    if (pendingOidcLogin || !oidcConfig) return;
    if (!window.isSecureContext || !crypto || !crypto.getRandomValues || !crypto.subtle) {
      showOidcError();
      return;
    }
    const verifier = randomBase64Url(48);
    const state = randomBase64Url(32);
    const popup = window.open("about:blank", "arima-oidc-login", "popup=yes,width=560,height=760");
    if (!popup) {
      showOidcError();
      return;
    }
    const pending = { state, verifier, popup, completed: false, timer: 0, timeoutTimer: 0, tokenEndpoint: "", closedSince: 0 };
    pendingOidcLogin = pending;
    try {
      const challenge = await pkceChallenge(verifier);
      const discovery = await fetchOidcDiscovery();
      if (pendingOidcLogin !== pending || pending.completed) return;
      pending.tokenEndpoint = discovery.token_endpoint;
      const authorizationUrl = new URL(discovery.authorization_endpoint);
      authorizationUrl.searchParams.set("response_type", "code");
      authorizationUrl.searchParams.set("client_id", oidcConfig.client_id);
      authorizationUrl.searchParams.set("redirect_uri", oidcRedirectUri());
      authorizationUrl.searchParams.set("scope", "openid");
      authorizationUrl.searchParams.set("state", state);
      authorizationUrl.searchParams.set("code_challenge", challenge);
      authorizationUrl.searchParams.set("code_challenge_method", "S256");
      popup.location.href = authorizationUrl.href;
      startOidcPolling(pending);
    } catch {
      failPendingOidcLogin(pending);
    }
  }
  document.querySelectorAll("[data-oidc-login]").forEach((button) => {
    button.addEventListener("click", () => { void startOidcLogin(); });
  });
  $("#oidc-logout").addEventListener("click", () => $("#procurement-disconnect").click());
  window.addEventListener("message", (event) => {
    const pending = pendingOidcLogin;
    if (!pending || pending.completed) return;
    if (event.origin !== location.origin || event.source !== pending.popup) return;
    const data = event.data;
    if (!data || data.type !== "arima-oidc-callback") return;
    void completeOidcCallback(pending, {
      code: typeof data.code === "string" ? data.code : null,
      state: typeof data.state === "string" ? data.state : null,
      error: typeof data.error === "string" ? data.error : null
    });
  });
  function handleOidcCallbackOnLoad() {
    const params = new URLSearchParams(location.search);
    if (!params.has("code") && !params.has("error") && !params.has("state")) return;
    const callback = { code: params.get("code"), state: params.get("state"), error: params.get("error") };
    if (window.opener && window.opener !== window) {
      try {
        window.opener.postMessage({ type: "arima-oidc-callback", code: callback.code, state: callback.state, error: callback.error }, location.origin);
      } catch {
        // The opener tab also polls this popup URL same-origin while it
        // is open; if neither hand-off lands, that login simply fails
        // closed there with the generic message.
      }
      history.replaceState({}, document.title, location.pathname);
      window.close();
      return;
    }
    // No opener reference (browsers sever it across the provider's
    // cross-origin hops): the signing-in tab polls this URL same-origin
    // and closes the popup. If no tab is waiting, strip the provider
    // response shortly after and fail closed with a generic message.
    window.setTimeout(() => {
      history.replaceState({}, document.title, location.pathname);
      showOidcError();
    }, 3000);
  }
  async function procurementRequest(path, options = {}) {
    if (!accessToken) throw new Error("Connect with an authorized OIDC access token first.");
    const headers = { Accept: "application/json", Authorization: "Bearer " + accessToken, ...(options.body ? { "Content-Type": "application/json" } : {}), ...(options.mutate ? { "Idempotency-Key": options.idempotencyKey || idempotencyKey() } : {}), ...(options.headers || {}) };
    const response = await fetch(apiBase() + "/api/v1" + path, { method: options.method || "GET", headers, body: options.body ? JSON.stringify(options.body) : undefined, signal: AbortSignal.timeout(12000) });
    const body = await response.json().catch(() => ({}));
    if (!response.ok) throw new Error(body.detail || ("Request failed (HTTP " + response.status + ")"));
    return body;
  }
  const setOptions = (target, rows, label, valueKey = "id") => {
    const el = typeof target === "string" ? $(target) : target;
    if (!el) return;
    const current = el.value;
    el.innerHTML = '<option value="">' + escapeHtml(label) + '</option>' + rows.map((row) => '<option value="' + escapeHtml(row[valueKey]) + '">' + escapeHtml(row.label) + '</option>').join("");
    if (rows.some((row) => String(row[valueKey]) === current)) el.value = current;
  };
  async function loadPurchaseOrderLines(orderId) {
    const requestId = ++purchaseOrderLineRequest;
    const generation = sessionGeneration;
    const lineSelect = $("#receipt-line");
    lineSelect.innerHTML = '<option value="">Loading order lines…</option>';
    if (!orderId) { lineSelect.innerHTML = '<option value="">Choose an order first</option>'; return; }
    try {
      const order = await procurementRequest("/procurement/purchase-orders/" + encodeURIComponent(orderId));
      if (requestId !== purchaseOrderLineRequest || generation !== sessionGeneration || $("#receipt-order").value !== orderId) return;
      const lines = (order.lines || []).filter((line) => compareDecimals(line.quantity_ordered, line.quantity_received) > 0);
      lineSelect.innerHTML = '<option value="">Select a remaining order line</option>' + lines.map((line) => {
        const remaining = subtractDecimals(line.quantity_ordered, line.quantity_received);
        return '<option value="' + escapeHtml(line.id) + '" data-remaining="' + escapeHtml(String(remaining)) + '">Line ' + escapeHtml(line.line_number) + ' · ' + escapeHtml(line.description || line.item_id) + ' · remaining ' + escapeHtml(String(remaining)) + '</option>';
      }).join("");
      if (!lines.length) lineSelect.innerHTML = '<option value="">No remaining quantities on this order</option>';
    } catch (error) {
      if (requestId !== purchaseOrderLineRequest || generation !== sessionGeneration || $("#receipt-order").value !== orderId) return;
      lineSelect.innerHTML = '<option value="">Unable to load order lines</option>';
      procurementMessage(error.message, "error");
    }
  }
  async function refreshFinance() {
    if (!accessToken) return;
    const generation = sessionGeneration;
    financeMessage("Loading tenant-scoped invoices and payment registers…");
    const tasks = [
      ["salesInvoices", "/sales/invoices"],
      ["supplierInvoices", "/finance/supplier-invoices"],
      ["customerReceipts", "/finance/customer-receipts"],
      ["supplierPayments", "/finance/supplier-payments"],
      ["supplierAdvances", "/finance/supplier-advances"],
      ["customers", "/crm/customers"],
      ["suppliers", "/procurement/suppliers"],
      ["accounts", "/accounting/accounts"],
      ["periods", "/accounting/periods"],
      ["bankAccounts", "/treasury/bank-accounts"]
    ];
    const results = await Promise.all(tasks.map(async ([key, path]) => {
      try { return [key, await procurementRequest(path), null]; }
      catch (error) { return [key, null, error]; }
    }));
    if (generation !== sessionGeneration || !accessToken) return;
    const data = Object.fromEntries(results.map(([key, value]) => [key, value]));
    const errors = results.filter(([, , error]) => error).map(([key, , error]) => key + ": " + error.message);
    const customers = new Map((data.customers || []).map((row) => [row.id, row.name || row.code || row.id]));
    const suppliers = new Map((data.suppliers || []).map((row) => [row.id, row.name || row.code || row.id]));
    const advances = data.supplierAdvances || [];
    $("#finance-advances").innerHTML = advances.length ? advances.map((row) =>
      '<tr><td><b>' + escapeHtml(row.advance_number) + '</b></td><td>' + escapeHtml(suppliers.get(row.supplier_id) || row.supplier_id) +
      '</td><td class="amount">' + escapeHtml(row.amount) + ' ' + escapeHtml(row.currency) +
      '</td><td><span class="status ' + (row.status === "FULLY_APPLIED" ? "paid" : row.status === "REQUESTED" || row.status === "APPROVED" ? "pending" : "review") + '">' + escapeHtml(row.status) + '</span></td><td>' +
      (row.status === "REQUESTED" ? '<button class="table-action" type="button" data-approve-advance="' + escapeHtml(row.id) + '">Approve</button>' : "—") + '</td></tr>'
    ).join("") : '<tr><td colspan="5" class="empty-cell">No supplier advances found.</td></tr>';

    const renderInvoices = (rows, partyMap, partyKey, empty) => rows.length ? rows.map((row) =>
      '<tr><td><b>' + escapeHtml(row.invoice_number) + '</b></td><td>' + escapeHtml(partyMap.get(row[partyKey]) || row[partyKey]) +
      '</td><td>' + escapeHtml(row.currency) + '</td><td class="amount">' + escapeHtml(row.subtotal) +
      '</td><td class="amount">' + escapeHtml(row.tax_amount) + '</td><td class="amount">' + escapeHtml(row.total_amount) +
      '</td><td><span class="status ' + (row.status === "POSTED" ? "paid" : "pending") + '">' + escapeHtml(row.status) + '</span></td></tr>'
    ).join("") : '<tr><td colspan="7" class="empty-cell">' + escapeHtml(empty) + '</td></tr>';
    const renderPayments = (rows, partyMap, partyKey, numberKey, dateKey, empty) => rows.length ? rows.map((row) =>
      '<tr><td><b>' + escapeHtml(row[numberKey]) + '</b></td><td>' + escapeHtml(partyMap.get(row[partyKey]) || row[partyKey]) +
      '</td><td>' + escapeHtml(row[dateKey]) + '</td><td class="amount">' + escapeHtml(row.amount) + ' ' + escapeHtml(row.currency) +
      '</td><td><span class="status ' + (row.status === "POSTED" ? "paid" : "pending") + '">' + escapeHtml(row.status) + '</span></td></tr>'
    ).join("") : '<tr><td colspan="5" class="empty-cell">' + escapeHtml(empty) + '</td></tr>';
    $("#finance-sales-invoices").innerHTML = renderInvoices(data.salesInvoices || [], customers, "customer_id", errors.some((e) => e.startsWith("salesInvoices:")) ? "Sales invoice access unavailable." : "No customer invoices found.");
    $("#finance-supplier-invoices").innerHTML = renderInvoices(data.supplierInvoices || [], suppliers, "supplier_id", errors.some((e) => e.startsWith("supplierInvoices:")) ? "Supplier invoice access unavailable." : "No supplier invoices found.");
    $("#finance-customer-receipts").innerHTML = renderPayments(data.customerReceipts || [], customers, "customer_id", "receipt_number", "received_on", "No customer receipts found.");
    $("#finance-supplier-payments").innerHTML = renderPayments(data.supplierPayments || [], suppliers, "supplier_id", "payment_number", "paid_on", "No supplier payments found.");
    const openPeriods = (data.periods || []).filter((row) => row.status === "OPEN").map((row) => ({ id: row.id, label: row.name + " · " + row.starts_on + "–" + row.ends_on }));
    document.querySelectorAll("[data-finance-period]").forEach((select) => setOptions(select, openPeriods, "Select open accounting period"));
    const activeAccounts = (data.accounts || []).filter((row) => row.is_active);
    document.querySelectorAll("[data-finance-account]").forEach((select) => {
      const allowed = (select.dataset.financeAccount || "").split(",").filter(Boolean);
      const options = activeAccounts.filter((row) => allowed.includes(row.account_type)).map((row) => ({ id: row.id, label: row.code + " · " + row.name + " (" + row.account_type + ")" }));
      setOptions(select, options, "Select compatible account");
    });
    const activeBanks = (data.bankAccounts || []).filter((row) => row.is_active).map((row) => ({ id: row.id, label: row.code + " · " + row.name + " · " + row.currency }));
    document.querySelectorAll("[data-finance-bank]").forEach((select) => setOptions(select, activeBanks, "Select active bank account"));
    const documentLabel = (row, numberKey, amountKey) => row[numberKey] + " · " + row[amountKey] + " " + row.currency;
    setOptions("#finance-sales-invoice-post-id", (data.salesInvoices || []).filter((row) => row.status === "DRAFT").map((row) => ({ id: row.id, label: documentLabel(row, "invoice_number", "total_amount") })), "Select draft customer invoice");
    setOptions("#finance-supplier-invoice-post-id", (data.supplierInvoices || []).filter((row) => row.status === "DRAFT").map((row) => ({ id: row.id, label: documentLabel(row, "invoice_number", "total_amount") })), "Select draft supplier invoice");
    setOptions("#finance-customer-receipt-post-id", (data.customerReceipts || []).filter((row) => row.status === "DRAFT").map((row) => ({ id: row.id, label: documentLabel(row, "receipt_number", "amount") })), "Select draft customer receipt");
    setOptions("#finance-supplier-payment-post-id", (data.supplierPayments || []).filter((row) => row.status === "DRAFT").map((row) => ({ id: row.id, label: documentLabel(row, "payment_number", "amount") })), "Select draft supplier payment");
    setOptions("#finance-customer-receipt-invoice", (data.salesInvoices || []).filter((row) => row.status === "POSTED").map((row) => ({ id: row.id, label: documentLabel(row, "invoice_number", "total_amount") })), "Select posted customer invoice");
    setOptions("#finance-supplier-payment-invoice", (data.supplierInvoices || []).filter((row) => row.status === "POSTED").map((row) => ({ id: row.id, label: documentLabel(row, "invoice_number", "total_amount") })), "Select posted supplier invoice");
    setOptions("#finance-advance-supplier", (data.suppliers || []).filter((row) => row.is_active).map((row) => ({ id: row.id, label: row.code + " · " + row.name })), "Select supplier");
    setOptions("#finance-advance-pay-id", advances.filter((row) => row.status === "APPROVED").map((row) => ({ id: row.id, label: row.advance_number + " · " + row.amount + " " + row.currency })), "Select approved advance");
    setOptions("#finance-advance-apply-id", advances.filter((row) => row.status === "PAID" || row.status === "PARTIALLY_APPLIED").map((row) => ({ id: row.id, label: row.advance_number + " · " + row.amount + " " + row.currency + " · " + row.status })), "Select paid advance");
    setOptions("#finance-advance-invoice-id", (data.supplierInvoices || []).filter((row) => row.status === "POSTED").map((row) => ({ id: row.id, label: documentLabel(row, "invoice_number", "total_amount") })), "Select posted supplier invoice");
    if (errors.length) financeMessage("Finance data loaded with permission or endpoint limitations: " + errors.join(" · "), "error");
    else financeMessage("Connected. Loaded " + (data.salesInvoices || []).length + " customer invoices, " + (data.supplierInvoices || []).length + " supplier invoices, " + (data.customerReceipts || []).length + " customer receipts and " + (data.supplierPayments || []).length + " supplier payments.", "success");
  }
  async function refreshInventory() {
    if (!accessToken) return;
    const generation = sessionGeneration;
    inventoryMessage("Loading tenant-scoped inventory items, warehouses, balances and stock ledger records…");
    const tasks = [
      ["items", "/inventory/items"],
      ["warehouses", "/inventory/warehouses"],
      ["balances", "/inventory/stock/balances"],
      ["movements", "/inventory/stock/movements"],
      ["adjustments", "/inventory/stock/adjustments"],
      ["transfers", "/inventory/stock/transfers"]
    ];
    const results = await Promise.all(tasks.map(async ([key, path]) => {
      try { return [key, await procurementRequest(path), null]; }
      catch (error) { return [key, null, error]; }
    }));
    if (generation !== sessionGeneration || !accessToken) return;
    const data = Object.fromEntries(results.map(([key, value]) => [key, value]));
    const errors = results.filter(([, , error]) => error).map(([key, , error]) => key + ": " + error.message);
    const items = data.items || [];
    const warehouses = data.warehouses || [];
    const balances = data.balances || [];
    const movements = data.movements || [];
    const adjustments = data.adjustments || [];
    const transfers = data.transfers || [];
    const itemNames = new Map(items.map((row) => [row.id, row.sku + " · " + row.name]));
    const warehouseNames = new Map(warehouses.map((row) => [row.id, row.name || row.code || row.id]));
    const hasError = (key) => errors.some((entry) => entry.startsWith(key + ":"));
    $("#inventory-items").innerHTML = items.length ? items.map((row) =>
      '<tr><td><b>' + escapeHtml(row.sku) + '</b></td><td>' + escapeHtml(row.name) + '</td><td>' + escapeHtml(row.base_uom) +
      '</td><td class="amount">' + escapeHtml(row.reorder_point) + '</td><td class="amount">' + escapeHtml(row.safety_stock) +
      '</td><td><span class="status ' + (row.is_active ? "paid" : "pending") + '">' + (row.is_active ? "Active" : "Inactive") + '</span></td></tr>'
    ).join("") : '<tr><td colspan="6" class="empty-cell">' + (hasError("items") ? "Inventory item access unavailable." : "No inventory items found.") + '</td></tr>';
    $("#inventory-warehouses").innerHTML = warehouses.length ? warehouses.map((row) =>
      '<tr><td><b>' + escapeHtml(row.code) + '</b></td><td>' + escapeHtml(row.name) + '</td><td>' + escapeHtml(row.location || "—") +
      '</td><td><span class="status ' + (row.is_active ? "paid" : "pending") + '">' + (row.is_active ? "Active" : "Inactive") + '</span></td></tr>'
    ).join("") : '<tr><td colspan="4" class="empty-cell">' + (hasError("warehouses") ? "Warehouse access unavailable." : "No warehouses found.") + '</td></tr>';
    $("#inventory-balances").innerHTML = balances.length ? balances.map((row) =>
      '<tr><td>' + escapeHtml(warehouseNames.get(row.warehouse_id) || row.warehouse_id) + '</td><td>' +
      escapeHtml(itemNames.get(row.item_id) || row.item_id) + '</td><td class="amount">' + escapeHtml(row.quantity_on_hand) +
      '</td><td class="amount">' + escapeHtml(row.quantity_reserved) + '</td><td class="amount">' + escapeHtml(row.available) + '</td></tr>'
    ).join("") : '<tr><td colspan="5" class="empty-cell">' + (hasError("balances") ? "Stock balance access unavailable." : "No stock balances found.") + '</td></tr>';
    $("#inventory-movements").innerHTML = movements.length ? movements.slice(0, 100).map((row) =>
      '<tr><td>' + escapeHtml(String(row.occurred_at || "").slice(0, 19).replace("T", " ")) + '</td><td>' +
      escapeHtml(warehouseNames.get(row.warehouse_id) || row.warehouse_id) + '</td><td>' +
      escapeHtml(itemNames.get(row.item_id) || row.item_id) + '</td><td>' + escapeHtml(row.movement_type) + '</td><td>' +
      escapeHtml(row.direction) + '</td><td class="amount">' + escapeHtml(row.quantity) + '</td></tr>'
    ).join("") : '<tr><td colspan="6" class="empty-cell">' + (hasError("movements") ? "Stock movement access unavailable." : "No stock movements found.") + '</td></tr>';
    $("#inventory-adjustments").innerHTML = adjustments.length ? adjustments.map((row) =>
      '<tr><td><b>' + escapeHtml(row.adjustment_number) + '</b></td><td>' +
      escapeHtml(warehouseNames.get(row.warehouse_id) || row.warehouse_id) + '</td><td>' + escapeHtml(row.reason) +
      '</td><td>' + escapeHtml(String((row.lines || []).length)) + '</td><td><span class="status ' +
      (row.status === "POSTED" ? "paid" : "pending") + '">' + escapeHtml(row.status) + '</span></td><td>' +
      (row.status === "DRAFT" ? '<button class="table-action" type="button" data-post-adjustment="' + escapeHtml(row.id) + '">Post adjustment</button>' : "—") + '</td></tr>'
    ).join("") : '<tr><td colspan="6" class="empty-cell">' + (hasError("adjustments") ? "Stock adjustment access unavailable." : "No stock adjustments found.") + '</td></tr>';
    $("#inventory-transfers").innerHTML = transfers.length ? transfers.map((row) =>
      '<tr><td><b>' + escapeHtml(row.transfer_number) + '</b></td><td>' +
      escapeHtml(warehouseNames.get(row.source_warehouse_id) || row.source_warehouse_id) + '</td><td>' +
      escapeHtml(warehouseNames.get(row.target_warehouse_id) || row.target_warehouse_id) + '</td><td>' +
      escapeHtml(String((row.lines || []).length)) + '</td><td><span class="status ' +
      (row.status === "POSTED" ? "paid" : "pending") + '">' + escapeHtml(row.status) + '</span></td><td>' +
      (row.status === "DRAFT" ? '<button class="table-action" type="button" data-post-transfer="' + escapeHtml(row.id) + '">Post transfer</button>' : "—") + '</td></tr>'
    ).join("") : '<tr><td colspan="6" class="empty-cell">' + (hasError("transfers") ? "Stock transfer access unavailable." : "No stock transfers found.") + '</td></tr>';
    const activeWarehouses = warehouses.filter((row) => row.is_active).map((row) => ({ id: row.id, label: row.code + " · " + row.name }));
    ["#inventory-adjustment-warehouse", "#inventory-transfer-source", "#inventory-transfer-target"].forEach((selector) => setOptions(selector, activeWarehouses, "Select warehouse"));
    const activeItems = items.filter((row) => row.is_active).map((row) => ({ id: row.id, label: row.sku + " · " + row.name + " (" + row.base_uom + ")" }));
    ["#inventory-adjustment-item", "#inventory-transfer-item"].forEach((selector) => setOptions(selector, activeItems, "Select inventory item"));
    if (errors.length) inventoryMessage("Some records could not be loaded. " + errors.join(" · "), "error");
    else inventoryMessage("Connected. Loaded " + items.length + " items, " + warehouses.length + " warehouses, " + balances.length + " stock balances and " + movements.length + " movements.", "success");
  }
  async function refreshCustomers() {
    if (!accessToken) return;
    const generation = sessionGeneration;
    customersMessage("Loading tenant-scoped customers and CRM pipeline…");
    const tasks = [
      ["customers", "/crm/customers"],
      ["leads", "/crm/leads"],
      ["contacts", "/crm/contacts"],
      ["opportunities", "/crm/opportunities"],
      ["campaigns", "/crm/campaigns"]
    ];
    const results = await Promise.all(tasks.map(async ([key, path]) => {
      try { return [key, await procurementRequest(path), null]; }
      catch (error) { return [key, null, error]; }
    }));
    if (generation !== sessionGeneration || !accessToken) return;
    const data = Object.fromEntries(results.map(([key, value]) => [key, value]));
    const errors = results.filter(([, , error]) => error).map(([key, , error]) => key + ": " + error.message);
    const hasError = (key) => errors.some((entry) => entry.startsWith(key + ":"));
    const customers = Array.isArray(data.customers) ? data.customers : [];
    const leads = Array.isArray(data.leads) ? data.leads : [];
    const contacts = Array.isArray(data.contacts) ? data.contacts : [];
    const opportunities = Array.isArray(data.opportunities) ? data.opportunities : [];
    const campaigns = Array.isArray(data.campaigns) ? data.campaigns : [];

    $("#customers-list").innerHTML = customers.length ? customers.map((row) =>
      '<tr><td><b>' + escapeHtml(row.code) + '</b></td><td>' + escapeHtml(row.name) + '</td><td>' + escapeHtml(row.email || "—") +
      '</td><td>' + escapeHtml(row.phone || "—") + '</td><td class="amount">' + escapeHtml(row.credit_limit) +
      '</td><td>' + escapeHtml(row.currency) + '</td><td><span class="status ' + (row.is_active ? "paid" : "pending") + '">' +
      (row.is_active ? "Active" : "Inactive") + '</span></td></tr>'
    ).join("") : '<tr><td colspan="7" class="empty-cell">' + (hasError("customers") ? "Customer directory unavailable for this session." : "No customers found.") + '</td></tr>';

    $("#crm-leads").innerHTML = leads.length ? leads.map((row) =>
      '<tr><td><b>' + escapeHtml(((row.first_name || "") + " " + (row.last_name || "")).trim()) + '</b></td><td>' +
      escapeHtml(row.email || "—") + '</td><td>' + escapeHtml(row.company || "—") +
      '</td><td>' + escapeHtml(row.source || "—") + '</td><td><span class="status ' +
      (row.status === "QUALIFIED" || row.status === "CONVERTED" ? "paid" : "pending") + '">' + escapeHtml(row.status) + '</span></td></tr>'
    ).join("") : '<tr><td colspan="5" class="empty-cell">' + (hasError("leads") ? "Lead access unavailable." : "No leads found.") + '</td></tr>';

    $("#crm-contacts").innerHTML = contacts.length ? contacts.map((row) =>
      '<tr><td><b>' + escapeHtml(((row.first_name || "") + " " + (row.last_name || "")).trim()) + '</b></td><td>' +
      escapeHtml(row.email || "—") + '</td><td>' + escapeHtml(row.company || "—") + '</td><td>' +
      escapeHtml(row.job_title || "—") + '</td><td>' + escapeHtml(row.phone || "—") + '</td></tr>'
    ).join("") : '<tr><td colspan="5" class="empty-cell">' + (hasError("contacts") ? "Contact access unavailable." : "No contacts found.") + '</td></tr>';

    $("#crm-opportunities").innerHTML = opportunities.length ? opportunities.map((row) =>
      '<tr><td><b>' + escapeHtml(row.name) + '</b></td><td class="amount">' + escapeHtml(row.estimated_value) +
      '</td><td>' + escapeHtml(String(row.probability)) + '%</td><td>' + escapeHtml(row.expected_close_date) +
      '</td><td><span class="status ' + (row.stage === "CLOSED_WON" ? "paid" : row.stage === "CLOSED_LOST" ? "pending" : "review") +
      '">' + escapeHtml(row.stage) + '</span></td></tr>'
    ).join("") : '<tr><td colspan="5" class="empty-cell">' + (hasError("opportunities") ? "Opportunity access unavailable." : "No opportunities found.") + '</td></tr>';

    $("#crm-campaigns").innerHTML = campaigns.length ? campaigns.map((row) =>
      '<tr><td><b>' + escapeHtml(row.name) + '</b></td><td>' + escapeHtml(row.start_date) + '</td><td>' +
      escapeHtml(row.end_date) + '</td><td class="amount">' + escapeHtml(row.budget) + '</td><td><span class="status ' +
      (row.status === "ACTIVE" ? "paid" : "pending") + '">' + escapeHtml(row.status) + '</span></td></tr>'
    ).join("") : '<tr><td colspan="5" class="empty-cell">' + (hasError("campaigns") ? "Campaign access unavailable." : "No campaigns found.") + '</td></tr>';

    if (errors.length) customersMessage("CRM data loaded with permission or endpoint limitations: " + errors.join(" · "), "error");
    else customersMessage("Connected. Loaded " + customers.length + " customer(s), " + leads.length + " lead(s), " + contacts.length + " contact(s), " + opportunities.length + " opportunity(ies) and " + campaigns.length + " campaign(s).", "success");
  }
  async function refreshIntegrations() {
    if (!accessToken) return;
    const generation = sessionGeneration;
    integrationsMessage("Loading unpublished tenant outbox events…");
    try {
      const rows = await procurementRequest("/integrations/outbox");
      if (generation !== sessionGeneration || !accessToken) return;
      const events = Array.isArray(rows) ? rows : [];
      $("#integrations-outbox").innerHTML = events.length ? events.map((row) => {
        const attempts = Number(row.attempts || 0);
        const hasError = Boolean(row.last_error);
        const statusClass = hasError ? "pending" : attempts > 0 ? "review" : "paid";
        const statusLabel = hasError ? "DELIVERY ERROR" : attempts > 0 ? "RETRYING" : "QUEUED";
        const payload = JSON.stringify(row.payload ?? {}, null, 2);
        return '<tr><td><b>' + escapeHtml(String(row.id || "").slice(0, 8)) + '</b></td><td>' +
          escapeHtml(row.event_type || "—") + '</td><td>' + escapeHtml(row.aggregate_type || "—") +
          '<br>' + escapeHtml(String(row.aggregate_id || "").slice(0, 8)) + '</td><td>' +
          escapeHtml(row.occurred_at || "—") + '</td><td>' + escapeHtml(String(attempts)) +
          '</td><td><span class="status ' + statusClass + '">' + statusLabel + '</span>' +
          (hasError ? '<br>' + escapeHtml(row.last_error) : "") +
          '</td><td><details class="outbox-payload"><summary>Preview JSON</summary><pre>' +
          escapeHtml(payload) + '</pre></details></td></tr>';
      }).join("") : '<tr><td colspan="7" class="empty-cell">No unpublished outbox events found.</td></tr>';
      const failed = events.filter((row) => Boolean(row.last_error)).length;
      integrationsMessage("Connected. Loaded " + events.length + " unpublished outbox event(s)" + (failed ? " · " + failed + " with a last delivery error." : "."), failed ? "info" : "success");
    } catch (error) {
      if (generation !== sessionGeneration || !accessToken) return;
      $("#integrations-outbox").innerHTML = '<tr><td colspan="7" class="empty-cell">Outbox access unavailable or endpoint error.</td></tr>';
      integrationsMessage("Outbox history unavailable: " + error.message + ". The endpoint separately requires integrations.outbox.read.", "error");
    }
  }
  async function refreshOverview() {
    if (!accessToken) return;
    const generation = sessionGeneration;
    overviewMessage("Loading live tenant overview from authenticated read endpoints…");
    ["revenue", "orders", "stock", "receivables"].forEach((key) => overviewMetric(key, "Loading…", "Loading tenant data…"));
    $("#overview-income").innerHTML = '<tr><td colspan="4" class="empty-cell">Loading income statement…</td></tr>';
    $("#overview-aging").innerHTML = '<tr><td colspan="5" class="empty-cell">Loading aging reports…</td></tr>';
    $("#transactions").innerHTML = '<tr><td colspan="6" class="empty-cell">Loading recent transactions…</td></tr>';
    $("#overview-alerts").innerHTML = '<div class="alert-row"><div><b>Loading inventory alerts…</b><small>Evaluating tenant stock balances.</small></div></div>';
    ["#overview-income-note", "#overview-aging-note", "#overview-transactions-note"].forEach((selector) => { $(selector).textContent = ""; });
    const tasks = [
      ["orders", "/sales/orders"],
      ["invoices", "/sales/invoices"],
      ["purchaseOrders", "/procurement/purchase-orders"],
      ["items", "/inventory/items"],
      ["balances", "/inventory/stock/balances"],
      ["receivables", "/finance/reports/receivables-aging"],
      ["payables", "/finance/reports/payables-aging"],
      ["income", "/accounting/reports/income-statement"]
    ];
    const results = await Promise.all(tasks.map(async ([key, path]) => {
      try { return [key, await procurementRequest(path), null]; }
      catch (error) { return [key, null, error]; }
    }));
    if (generation !== sessionGeneration || !accessToken) return;
    const data = Object.fromEntries(results.map(([key, value]) => [key, value]));
    const errors = results.filter(([, , error]) => error).map(([key, , error]) => key + ": " + error.message);
    const hasError = (key) => errors.some((entry) => entry.startsWith(key + ":"));

    const income = data.income;
    if (income && typeof income === "object") {
      const totals = Array.isArray(income.totals_by_currency) ? income.totals_by_currency : [];
      $("#overview-income").innerHTML = totals.length ? totals.map((row) =>
        '<tr><td><b>' + escapeHtml(row.currency) + '</b></td><td class="amount">' + escapeHtml(row.revenue) +
        '</td><td class="amount">' + escapeHtml(row.expenses) + '</td><td class="amount">' + escapeHtml(row.net_income) + '</td></tr>'
      ).join("") : '<tr><td colspan="4" class="empty-cell">No posted revenue or expense activity found.</td></tr>';
      $("#overview-income-note").textContent = "From " + (income.from_date || "—") + " to " + (income.as_of || "—") + " · posted general ledger.";
      const revenue = totals.map((row) => escapeHtml(row.currency) + " " + escapeHtml(row.revenue));
      overviewMetric("revenue", revenue.length ? revenue.join("<br>") : "0", totals.length ? "From " + (income.from_date || "—") + " to " + (income.as_of || "—") : "No posted revenue for this range.");
    } else {
      $("#overview-income").innerHTML = '<tr><td colspan="4" class="empty-cell">' + (hasError("income") ? "Income statement unavailable." : "No income statement data.") + '</td></tr>';
      $("#overview-income-note").textContent = hasError("income") ? "Income statement requires accounting.journals.read." : "";
      overviewMetric("revenue", "Unavailable", "Income statement access unavailable.");
    }

    const orders = data.orders;
    if (Array.isArray(orders)) {
      const counts = new Map();
      orders.forEach((row) => { const status = row.status || "UNKNOWN"; counts.set(status, (counts.get(status) || 0) + 1); });
      const breakdown = Array.from(counts.entries()).map(([status, count]) => escapeHtml(String(count)) + " " + escapeHtml(status)).join(" · ");
      overviewMetric("orders", escapeHtml(String(orders.length)), orders.length ? breakdown : "No sales orders found.");
    } else {
      overviewMetric("orders", "Unavailable", "Sales order access unavailable.");
    }

    const receivables = data.receivables;
    if (receivables && typeof receivables === "object") {
      const totals = Array.isArray(receivables.totals_by_currency) ? receivables.totals_by_currency : [];
      const outstanding = totals.map((row) => escapeHtml(row.currency) + " " + escapeHtml(row.total));
      overviewMetric("receivables", outstanding.length ? outstanding.join("<br>") : "0", String(receivables.invoice_count ?? 0) + " open invoice(s) as of " + (receivables.as_of || "—"));
    } else {
      overviewMetric("receivables", "Unavailable", "Receivables aging access unavailable.");
    }

    let alerts = null;
    if (Array.isArray(data.items) && Array.isArray(data.balances)) {
      try {
        const availableByItem = new Map();
        data.balances.forEach((row) => {
          const current = availableByItem.get(row.item_id) || "0";
          availableByItem.set(row.item_id, addDecimals(current, row.available ?? "0"));
        });
        alerts = data.items.filter((item) => item.is_active).map((item) => {
          const available = availableByItem.get(item.id) || "0";
          const reorder = item.reorder_point ?? "0";
          const safety = item.safety_stock ?? "0";
          const threshold = compareDecimals(reorder, safety) >= 0 ? reorder : safety;
          return { item, available, threshold, low: compareDecimals(threshold, "0") > 0 && compareDecimals(available, threshold) <= 0 };
        }).filter((entry) => entry.low);
      } catch (error) {
        alerts = null;
        errors.push("inventory summary: " + error.message);
      }
    }
    if (alerts) {
      const activeItems = Array.isArray(data.items) ? data.items.filter((item) => item.is_active).length : 0;
      overviewMetric("stock", escapeHtml(String(alerts.length)), alerts.length ? alerts.length + " of " + activeItems + " active item(s) at or below threshold" : (activeItems ? "No active items at or below threshold." : "No active inventory items found."));
      $("#overview-alerts").innerHTML = alerts.length ? alerts.slice(0, 6).map((entry) => {
        const item = entry.item;
        return '<div class="alert-row"><span class="product-icon">📦</span><div><b>' + escapeHtml(item.name) + '</b><small>' +
          escapeHtml(item.sku) + ' · available ' + escapeHtml(entry.available) + ' ' + escapeHtml(item.base_uom) +
          ' · threshold ' + escapeHtml(entry.threshold) + '</small></div><span class="stock low">' +
          escapeHtml(entry.available) + ' left</span></div>';
      }).join("") + (alerts.length > 6 ? '<div class="alert-row"><div><b>' + escapeHtml(String(alerts.length - 6)) + ' more low-stock item(s)</b><small>Open Inventory to review all balances.</small></div></div>' : "")
      : '<div class="alert-row"><div><b>No low-stock alerts</b><small>No active items are at or below their reorder or safety threshold.</small></div></div>';
    } else {
      overviewMetric("stock", "Unavailable", "Inventory items or stock balances unavailable.");
      $("#overview-alerts").innerHTML = '<div class="alert-row"><div><b>Inventory alerts unavailable</b><small>' +
        (hasError("items") ? "Inventory item access unavailable." : hasError("balances") ? "Stock balance access unavailable." : "Inventory thresholds could not be evaluated.") +
        '</small></div></div>';
    }

    const renderAgingRows = (report, label) => {
      if (!report || typeof report !== "object") return '<tr><td colspan="5" class="empty-cell">' + escapeHtml(label) + ' aging unavailable.</td></tr>';
      const totals = Array.isArray(report.totals_by_currency) ? report.totals_by_currency : [];
      if (!totals.length) return '<tr><td colspan="5" class="empty-cell">No open ' + escapeHtml(label.toLowerCase()) + ' invoices found.</td></tr>';
      return totals.map((row) =>
        '<tr><td>' + escapeHtml(label) + '</td><td><b>' + escapeHtml(row.currency) + '</b></td><td class="amount">' +
        escapeHtml(row.total) + '</td><td class="amount">' + escapeHtml(row.current) + '</td><td class="amount">' +
        escapeHtml(row.over_90) + '</td></tr>'
      ).join("");
    };
    $("#overview-aging").innerHTML = renderAgingRows(data.receivables, "Receivable") + renderAgingRows(data.payables, "Payable");
    const agingNotes = [];
    if (data.receivables) agingNotes.push("Receivables as of " + (data.receivables.as_of || "—") + " · " + String(data.receivables.invoice_count ?? 0) + " open invoice(s)");
    if (hasError("receivables")) agingNotes.push("Receivables aging unavailable.");
    if (data.payables) agingNotes.push("Payables as of " + (data.payables.as_of || "—") + " · " + String(data.payables.invoice_count ?? 0) + " open invoice(s)");
    if (hasError("payables")) agingNotes.push("Payables aging unavailable.");
    $("#overview-aging-note").textContent = agingNotes.join(" · ");

    const shortId = (value) => value ? String(value).slice(0, 8) : "—";
    const statusClass = (status) => ["POSTED", "CONFIRMED", "RECEIVED", "COMPLETED"].includes(status) ? "paid" : status === "DRAFT" ? "pending" : "review";
    const records = [];
    if (Array.isArray(data.orders)) data.orders.forEach((row) => records.push({
      sortDate: row.created_at || "",
      reference: row.order_number || "—",
      type: "Sales order",
      party: row.customer_name || shortId(row.customer_id),
      date: String(row.created_at || "").slice(0, 10),
      amount: "—",
      status: row.status || "—"
    }));
    if (Array.isArray(data.purchaseOrders)) data.purchaseOrders.forEach((row) => records.push({
      sortDate: row.created_at || "",
      reference: row.order_number || "—",
      type: "Purchase order",
      party: shortId(row.supplier_id),
      date: String(row.created_at || "").slice(0, 10),
      amount: "—",
      status: row.status || "—"
    }));
    if (Array.isArray(data.invoices)) data.invoices.forEach((row) => records.push({
      sortDate: "",
      reference: row.invoice_number || "—",
      type: "Sales invoice",
      party: shortId(row.customer_id),
      date: "—",
      amount: row.total_amount ? String(row.total_amount) + (row.currency ? " " + row.currency : "") : "—",
      status: row.status || "—"
    }));
    records.sort((a, b) => String(b.sortDate).localeCompare(String(a.sortDate)));
    const visibleRecords = records.slice(0, 12);
    $("#transactions").innerHTML = visibleRecords.length ? visibleRecords.map((row) =>
      '<tr><td><b>' + escapeHtml(row.reference) + '</b></td><td>' + escapeHtml(row.type) + '</td><td>' +
      escapeHtml(row.party) + '</td><td>' + escapeHtml(row.date || "—") + '</td><td class="amount">' +
      escapeHtml(row.amount.trim()) + '</td><td><span class="status ' + statusClass(row.status) + '">' + escapeHtml(row.status) + '</span></td></tr>'
    ).join("") : '<tr><td colspan="6" class="empty-cell">' + (hasError("orders") || hasError("invoices") || hasError("purchaseOrders") ? "No transaction records loaded; some sources are unavailable." : "No sales orders, sales invoices or purchase orders found.") + '</td></tr>';
    const txNotes = [];
    if (records.length) txNotes.push("Showing latest " + visibleRecords.length + " of " + records.length + " record(s).");
    const unavailableTx = [];
    if (hasError("orders")) unavailableTx.push("sales orders");
    if (hasError("invoices")) unavailableTx.push("sales invoices");
    if (hasError("purchaseOrders")) unavailableTx.push("purchase orders");
    if (unavailableTx.length) txNotes.push("Unavailable: " + unavailableTx.join(", ") + ".");
    if (Array.isArray(data.purchaseOrders) && data.purchaseOrders.length) txNotes.push("Purchase order amounts are not provided by the list endpoint.");
    $("#overview-transactions-note").textContent = txNotes.join(" · ");

    if (errors.length) overviewMessage("Overview loaded with permission or endpoint limitations: " + errors.join(" · "), "error");
    else overviewMessage("Connected. Overview composed from live tenant records: " + (Array.isArray(data.orders) ? data.orders.length : 0) + " sales order(s), " + (Array.isArray(data.invoices) ? data.invoices.length : 0) + " sales invoice(s), " + (Array.isArray(data.purchaseOrders) ? data.purchaseOrders.length : 0) + " purchase order(s), " + (Array.isArray(data.items) ? data.items.length : 0) + " item(s).", "success");
    if ($("#search").value.trim()) $("#search").dispatchEvent(new Event("input"));
  }
  async function refreshReports() {
    if (!accessToken) return;
    const generation = sessionGeneration;
    reportsMessage("Loading tenant-scoped financial reports…");
    const asOfParams = new URLSearchParams();
    const rangeParams = new URLSearchParams();
    const fromDate = $("#reports-from-date").value;
    const asOf = $("#reports-as-of").value;
    if (asOf) { asOfParams.set("as_of", asOf); rangeParams.set("as_of", asOf); }
    if (fromDate) rangeParams.set("from_date", fromDate);
    const asOfQuery = asOfParams.toString() ? "?" + asOfParams.toString() : "";
    const rangeQuery = rangeParams.toString() ? "?" + rangeParams.toString() : "";
    const tasks = [
      ["trial", "/accounting/reports/trial-balance" + asOfQuery],
      ["income", "/accounting/reports/income-statement" + rangeQuery],
      ["balance", "/accounting/reports/balance-sheet" + asOfQuery],
      ["receivables", "/finance/reports/receivables-aging" + asOfQuery],
      ["payables", "/finance/reports/payables-aging" + asOfQuery],
      ["integrity", "/finance/reports/posting-integrity"]
    ];
    const results = await Promise.all(tasks.map(async ([key, path]) => {
      try { return [key, await procurementRequest(path), null]; }
      catch (error) { return [key, null, error]; }
    }));
    if (generation !== sessionGeneration || !accessToken) return;
    const data = Object.fromEntries(results.map(([key, value]) => [key, value]));
    const errors = results.filter(([, , error]) => error).map(([key, , error]) => key + ": " + error.message);
    const hasError = (key) => errors.some((entry) => entry.startsWith(key + ":"));
    const renderRows = (selector, rows, mapper, emptyText, colspan) => {
      $(selector).innerHTML = rows.length ? rows.map(mapper).join("") : '<tr><td colspan="' + colspan + '" class="empty-cell">' + escapeHtml(emptyText) + '</td></tr>';
    };
    const trial = data.trial;
    if (trial) {
      renderRows("#report-trial-balance", trial.accounts || [], (row) =>
        '<tr><td><b>' + escapeHtml(row.code) + '</b></td><td>' + escapeHtml(row.name) + '</td><td>' + escapeHtml(row.account_type) +
        '</td><td>' + escapeHtml(row.normal_balance) + '</td><td>' + escapeHtml(row.currency || "—") + '</td><td class="amount">' +
        escapeHtml(row.debit_total) + '</td><td class="amount">' + escapeHtml(row.credit_total) + '</td><td class="amount">' +
        escapeHtml(row.debit_balance) + '</td><td class="amount">' + escapeHtml(row.credit_balance) + '</td></tr>',
        "No trial balance accounts found.", 9);
      const totals = (trial.totals_by_currency || []).map((row) => row.currency + ": debit " + row.debit + ", credit " + row.credit + ", " + (row.balanced ? "balanced" : "UNBALANCED")).join(" · ");
      $("#report-trial-totals").textContent = "As of " + trial.as_of + " · " + (totals || "No posted journals for this tenant.");
    } else {
      renderRows("#report-trial-balance", [], null, hasError("trial") ? "Trial balance unavailable." : "No trial balance data.", 9);
      $("#report-trial-totals").textContent = "";
    }
    const income = data.income;
    if (income) {
      renderRows("#report-income-statement", income.accounts || [], (row) =>
        '<tr><td>' + escapeHtml(row.account_type) + '</td><td><b>' + escapeHtml(row.code) + '</b></td><td>' + escapeHtml(row.name) +
        '</td><td>' + escapeHtml(row.currency) + '</td><td class="amount">' + escapeHtml(row.net_activity) + '</td></tr>',
        "No revenue or expense activity found.", 5);
      const totals = (income.totals_by_currency || []).map((row) => row.currency + ": revenue " + row.revenue + ", expenses " + row.expenses + ", net income " + row.net_income).join(" · ");
      $("#report-income-totals").textContent = "From " + income.from_date + " to " + income.as_of + " · " + (totals || "No revenue or expense activity for this range.");
    } else {
      renderRows("#report-income-statement", [], null, hasError("income") ? "Income statement unavailable." : "No income statement data.", 5);
      $("#report-income-totals").textContent = "";
    }
    const balance = data.balance;
    if (balance) {
      renderRows("#report-balance-sheet", balance.accounts || [], (row) =>
        '<tr><td>' + escapeHtml(row.account_type) + '</td><td><b>' + escapeHtml(row.code) + '</b></td><td>' + escapeHtml(row.name) +
        '</td><td>' + escapeHtml(row.currency) + '</td><td class="amount">' + escapeHtml(row.balance) + '</td></tr>',
        "No asset, liability or equity balances found.", 5);
      const totals = (balance.totals_by_currency || []).map((row) => row.currency + ": assets " + row.assets + ", liabilities " + row.liabilities + ", equity " + row.equity).join(" · ");
      $("#report-balance-totals").textContent = "As of " + balance.as_of + " · " + (totals || "No balance sheet activity.") + (balance.note ? " · " + balance.note : "");
    } else {
      renderRows("#report-balance-sheet", [], null, hasError("balance") ? "Balance sheet unavailable." : "No balance sheet data.", 5);
      $("#report-balance-totals").textContent = "";
    }
    const renderAging = (key, prefix) => {
      const report = data[key];
      const totalsEl = $("#report-" + prefix + "-totals");
      if (!report) {
        renderRows("#report-" + prefix + "-aging", [], null, hasError(key) ? "Aging report unavailable." : "No aging report data.", 8);
        totalsEl.textContent = "";
        return;
      }
      renderRows("#report-" + prefix + "-aging", report.invoices || [], (row) =>
        '<tr><td><b>' + escapeHtml(row.invoice_number) + '</b></td><td>' + escapeHtml(row.party_id) + '</td><td>' +
        escapeHtml(row.due_date || "—") + '</td><td>' + escapeHtml(row.currency) + '</td><td class="amount">' +
        escapeHtml(row.invoice_total) + '</td><td class="amount">' + escapeHtml(row.outstanding) + '</td><td>' +
        escapeHtml(String(row.days_overdue)) + '</td><td>' + escapeHtml(row.aging_bucket) + '</td></tr>',
        "No open invoices found.", 8);
      const totals = (report.totals_by_currency || []).map((row) =>
        row.currency + ": total " + row.total + " (current " + row.current + ", 1-30 " + row.days_1_30 + ", 31-60 " + row.days_31_60 +
        ", 61-90 " + row.days_61_90 + ", >90 " + row.over_90 + ")").join(" · ");
      totalsEl.textContent = "As of " + report.as_of + " · " + report.invoice_count + " open invoice(s) · " + (totals || "No outstanding balances.");
    };
    renderAging("receivables", "receivables");
    renderAging("payables", "payables");
    const integrity = data.integrity;
    const statusEl = $("#report-posting-status");
    if (integrity) {
      statusEl.textContent = integrity.healthy ? "Healthy: all checked posted document types have matching posted journals and allocations." : "Found " + integrity.issue_count + " posting integrity issue(s).";
      statusEl.className = "procurement-message " + (integrity.healthy ? "success" : "error");
      renderRows("#report-posting-issues", integrity.issues || [], (row) =>
        '<tr><td>' + escapeHtml(row.document_type) + '</td><td><b>' + escapeHtml(row.document_number) + '</b></td><td>' +
        escapeHtml(row.currency) + '</td><td class="amount">' + escapeHtml(row.document_amount) + '</td><td>' +
        escapeHtml(row.issue) + '</td></tr>', "No posting integrity issues found.", 5);
    } else {
      statusEl.textContent = hasError("integrity") ? "Posting integrity unavailable for this session." : "No posting integrity result.";
      statusEl.className = "procurement-message error";
      renderRows("#report-posting-issues", [], null, "Posting integrity unavailable.", 5);
    }
    if (errors.length) reportsMessage("Reports loaded with permission or endpoint limitations: " + errors.join(" · "), "error");
    else reportsMessage("Connected. Financial reports loaded from posted tenant records.", "success");
  }
  async function refreshPeople() {
    if (!accessToken) return;
    const generation = sessionGeneration;
    peopleMessage("Loading employees, attendance and departments…");
    const tasks = [
      ["employees", "/people/employees"],
      ["attendance", "/people/attendance"],
      ["departments", "/people/departments"]
    ];
    const results = await Promise.all(tasks.map(async ([key, path]) => {
      try { return [key, await procurementRequest(path), null]; }
      catch (error) { return [key, null, error]; }
    }));
    if (generation !== sessionGeneration || !accessToken) return;
    const data = Object.fromEntries(results.map(([key, value]) => [key, value]));
    const errors = results.filter(([, , error]) => error).map(([key, , error]) => key + ": " + error.message);
    const hasError = (key) => errors.some((entry) => entry.startsWith(key + ":"));
    const employees = data.employees || [];
    const attendance = data.attendance || [];
    const departments = data.departments || [];
    const employeeNames = new Map(employees.map((row) => [row.id, (row.employee_number || "") + " · " + (row.first_name || "") + " " + (row.last_name || "")]));
    const departmentNames = new Map(departments.map((row) => [row.id, row.name]));

    $("#people-employees").innerHTML = employees.length ? employees.map((row) =>
      '<tr><td><b>' + escapeHtml(row.employee_number) + '</b></td><td>' +
      escapeHtml((row.first_name + " " + (row.last_name || "")).trim()) + '</td><td>' + escapeHtml(row.email || "—") +
      '</td><td>' + escapeHtml(row.department || "—") + '</td><td>' + escapeHtml(row.job_title || "—") +
      '</td><td>' + escapeHtml(row.hire_date || "—") + '</td><td><span class="status ' +
      (row.employment_status === "ACTIVE" ? "paid" : "pending") + '">' + escapeHtml(row.employment_status) + '</span></td></tr>'
    ).join("") : '<tr><td colspan="7" class="empty-cell">' + (hasError("employees") ? "Employee access unavailable." : "No employees found.") + '</td></tr>';

    $("#people-attendance").innerHTML = attendance.length ? attendance.map((row) =>
      '<tr><td>' + escapeHtml(row.work_date) + '</td><td>' +
      escapeHtml(employeeNames.get(row.employee_id) || row.employee_number || row.employee_id) + '</td><td>' +
      escapeHtml(row.clock_in_at || "—") + '</td><td>' + escapeHtml(row.clock_out_at || "—") + '</td><td>' +
      escapeHtml(row.note || "—") + '</td></tr>'
    ).join("") : '<tr><td colspan="5" class="empty-cell">' + (hasError("attendance") ? "Attendance access unavailable." : "No attendance entries found.") + '</td></tr>';

    $("#people-departments").innerHTML = departments.length ? departments.map((row) =>
      '<tr><td><b>' + escapeHtml(row.name) + '</b></td><td>' + escapeHtml(row.description || "—") +
      '</td><td>' + escapeHtml(departmentNames.get(row.parent_department_id) || "—") +
      '</td><td>' + escapeHtml(row.created_at || "—") + '</td></tr>'
    ).join("") : '<tr><td colspan="4" class="empty-cell">' + (hasError("departments") ? "Department access unavailable." : "No departments found.") + '</td></tr>';

    setOptions("#people-attendance-employee", employees.filter((row) => row.employment_status === "ACTIVE").map((row) => ({
      id: row.id,
      label: row.employee_number + " · " + ((row.first_name + " " + (row.last_name || "")).trim()) + (row.department ? " · " + row.department : "")
    })), "Select active employee");
    setOptions("#people-department-parent", departments.map((row) => ({ id: row.id, label: row.name })), "No parent");

    if (errors.length) peopleMessage("People data loaded with permission or endpoint limitations: " + errors.join(" · "), "error");
    else peopleMessage("Connected. Loaded " + employees.length + " employee(s), " + attendance.length + " attendance record(s) and " + departments.length + " department(s).", "success");
  }
  function syncTreasuryReconRows() {
    const rows = Array.from(document.querySelectorAll("#treasury-recon-matches [data-recon-match]"));
    rows.forEach((row) => {
      const remove = row.querySelector("[data-remove-recon-match]");
      if (remove) remove.hidden = rows.length === 1;
    });
  }
  function resetTreasuryReconMatches() {
    const container = $("#treasury-recon-matches");
    container.querySelectorAll("[data-recon-match]").forEach((row, index) => { if (index > 0) row.remove(); });
    const first = container.querySelector("[data-recon-match]");
    if (first) {
      const select = first.querySelector('select[name="statement_line_id"]');
      if (select) select.innerHTML = '<option value="">Connect to load unreconciled lines</option>';
      const input = first.querySelector('input[name="journal_line_id"]');
      if (input) input.value = "";
    }
    syncTreasuryReconRows();
  }
  async function refreshTreasury() {
    if (!accessToken) return;
    const generation = sessionGeneration;
    treasuryMessage("Loading tenant bank accounts, statement lines and active ASSET ledger accounts…");
    const tasks = [
      ["bankAccounts", "/treasury/bank-accounts"],
      ["statementLines", "/treasury/bank-statements/lines"],
      ["accounts", "/accounting/accounts"]
    ];
    const results = await Promise.all(tasks.map(async ([key, path]) => {
      try { return [key, await procurementRequest(path), null]; }
      catch (error) { return [key, null, error]; }
    }));
    if (generation !== sessionGeneration || !accessToken) return;
    const data = Object.fromEntries(results.map(([key, value]) => [key, value]));
    const errors = results.filter(([, , error]) => error).map(([key, , error]) => key + ": " + error.message);
    const hasError = (key) => errors.some((entry) => entry.startsWith(key + ":"));
    const bankAccounts = Array.isArray(data.bankAccounts) ? data.bankAccounts : [];
    const statementLines = Array.isArray(data.statementLines) ? data.statementLines : [];
    const accounts = Array.isArray(data.accounts) ? data.accounts : [];
    const bankNames = new Map(bankAccounts.map((row) => [row.id, row.code + " · " + row.name]));
    const activeBanks = bankAccounts.filter((row) => row.is_active);
    const assetAccounts = accounts.filter((row) => row.is_active && row.account_type === "ASSET");
    const unreconciled = statementLines.filter((row) => !row.reconciled);

    $("#treasury-accounts").innerHTML = bankAccounts.length ? bankAccounts.map((row) =>
      '<tr><td><b>' + escapeHtml(row.code) + '</b></td><td>' + escapeHtml(row.name) +
      '</td><td>' + escapeHtml(row.bank_name) + '</td><td>' + escapeHtml(row.account_reference) +
      '</td><td>' + escapeHtml(row.currency) + '</td><td><span class="status ' +
      (row.is_active ? "paid" : "pending") + '">' + (row.is_active ? "ACTIVE" : "INACTIVE") + '</span></td></tr>'
    ).join("") : '<tr><td colspan="6" class="empty-cell">' + (hasError("bankAccounts") ? "Bank account access unavailable." : "No bank accounts found.") + '</td></tr>';

    $("#treasury-statements").innerHTML = statementLines.length ? statementLines.map((row) =>
      '<tr><td><b>' + escapeHtml(bankNames.get(row.bank_account_id) || row.bank_account_id) + '</b></td><td>' +
      escapeHtml(row.external_reference) + '</td><td>' + escapeHtml(row.transaction_date) +
      '</td><td>' + escapeHtml(row.description || "—") + '</td><td class="amount">' +
      escapeHtml(row.amount) + '</td><td>' + escapeHtml(row.currency) + '</td><td><span class="status ' +
      (row.reconciled ? "paid" : "pending") + '">' + (row.reconciled ? "RECONCILED" : "UNRECONCILED") + '</span></td></tr>'
    ).join("") : '<tr><td colspan="7" class="empty-cell">' + (hasError("statementLines") ? "Statement line access unavailable." : "No statement lines found.") + '</td></tr>';

    const bankOptions = activeBanks.map((row) => ({ id: row.id, label: row.code + " · " + row.name + " · " + row.currency }));
    setOptions("#treasury-map-bank", bankOptions, "Select active bank account");
    setOptions("#treasury-statement-bank", bankOptions, "Select active bank account");
    setOptions("#treasury-recon-bank", bankOptions, "Select active bank account");
    setOptions("#treasury-map-ledger", assetAccounts.map((row) => ({ id: row.id, label: row.code + " · " + row.name + " (ASSET)" })), "Select active ASSET ledger account");
    const unreconciledOptions = unreconciled.map((row) => ({
      id: row.id,
      label: (bankNames.get(row.bank_account_id) || row.bank_account_id) + " · " + row.transaction_date + " · " + row.amount + " " + row.currency + " · " + row.external_reference
    }));
    document.querySelectorAll('#treasury-recon-matches select[name="statement_line_id"]').forEach((select, index) => {
      setOptions(select, unreconciledOptions, index === 0 ? "Select unreconciled statement line" : "Select another unreconciled statement line");
    });

    if (errors.length) treasuryMessage("Treasury data loaded with permission or endpoint limitations: " + errors.join(" · "), "error");
    else treasuryMessage("Connected. Loaded " + bankAccounts.length + " bank account(s), " + statementLines.length + " statement line(s) (" + unreconciled.length + " unreconciled) and " + assetAccounts.length + " active ASSET ledger account(s).", "success");
  }
  async function refreshManufacturing() {
    if (!accessToken) return;
    const generation = sessionGeneration;
    manufacturingMessage("Loading bills of material, work orders, production runs and machine status…");
    const tasks = [
      ["boms", "/manufacturing/boms"],
      ["workOrders", "/manufacturing/work-orders"],
      ["items", "/inventory/items"],
      ["productionRuns", "/manufacturing/production-runs"],
      ["machineStatus", "/manufacturing/machine-status"]
    ];
    const results = await Promise.all(tasks.map(async ([key, path]) => {
      try { return [key, await procurementRequest(path), null]; }
      catch (error) { return [key, null, error]; }
    }));
    if (generation !== sessionGeneration || !accessToken) return;
    const data = Object.fromEntries(results.map(([key, value]) => [key, value]));
    const errors = results.filter(([, , error]) => error).map(([key, , error]) => key + ": " + error.message);
    const hasError = (key) => errors.some((entry) => entry.startsWith(key + ":"));
    const boms = data.boms || [];
    const workOrders = data.workOrders || [];
    const items = data.items || [];
    const productionRuns = data.productionRuns || [];
    const machineStatus = data.machineStatus || [];
    const itemNames = new Map(items.map((row) => [row.id, row.sku + " · " + row.name]));
    const bomNames = new Map(boms.map((row) => [row.id, row.code + " · " + row.name]));
    const workOrderNames = new Map(workOrders.map((row) => [row.id, row.order_number]));
    const itemLabel = (id) => itemNames.get(id) || id;

    $("#manufacturing-boms").innerHTML = boms.length ? boms.map((row) => {
      const lines = Array.isArray(row.lines) ? row.lines : [];
      const components = lines.map((line) => (itemNames.get(line.component_item_id) || line.component_item_id) + " × " + line.quantity + (line.scrap_percent && line.scrap_percent !== "0" ? " (+" + line.scrap_percent + "% scrap)" : "")).join("; ");
      return '<tr><td><b>' + escapeHtml(row.code) + '</b></td><td>' + escapeHtml(row.name) + '</td><td>' +
        escapeHtml(itemLabel(row.output_item_id)) + '</td><td class="amount">' + escapeHtml(row.output_quantity) +
        '</td><td>' + escapeHtml(components || "—") + '</td><td><span class="status ' +
        (row.status === "ACTIVE" ? "paid" : "pending") + '">' + escapeHtml(row.status) + '</span></td><td>' +
        (row.status === "DRAFT" ? '<button class="table-action" type="button" data-activate-bom="' + escapeHtml(row.id) + '">Activate BOM</button>' : "—") + '</td></tr>';
    }).join("") : '<tr><td colspan="7" class="empty-cell">' + (hasError("boms") ? "BOM access unavailable." : "No bills of material found.") + '</td></tr>';

    $("#manufacturing-work-orders").innerHTML = workOrders.length ? workOrders.map((row) =>
      '<tr><td><b>' + escapeHtml(row.order_number) + '</b></td><td>' +
      escapeHtml(bomNames.get(row.bom_id) || row.bom_id) + '</td><td>' + escapeHtml(itemLabel(row.output_item_id)) +
      '</td><td class="amount">' + escapeHtml(row.planned_quantity) + '</td><td class="amount">' +
      escapeHtml(row.completed_quantity) + '</td><td><span class="status ' +
      (row.status === "RELEASED" ? "paid" : "pending") + '">' + escapeHtml(row.status) + '</span></td><td>' +
      escapeHtml([row.planned_start, row.planned_end].filter(Boolean).join(" → ") || "—") + '</td><td>' +
      (row.status === "PLANNED" ? '<button class="table-action" type="button" data-release-work-order="' + escapeHtml(row.id) + '">Release order</button>' : "—") + '</td></tr>'
    ).join("") : '<tr><td colspan="8" class="empty-cell">' + (hasError("workOrders") ? "Work order access unavailable." : "No work orders found.") + '</td></tr>';

    const activeItems = items.filter((row) => row.is_active).map((row) => ({ id: row.id, label: row.sku + " · " + row.name }));
    setOptions("#manufacturing-bom-output", activeItems, "Select active output item");
    setOptions("#manufacturing-bom-component", activeItems, "Select active component item");
    const bomSelect = $("#manufacturing-wo-bom");
    const selectedBom = bomSelect.value;
    bomSelect.innerHTML = '<option value="">Select active BOM</option>' + boms.filter((row) => row.status === "ACTIVE").map((row) =>
      '<option value="' + escapeHtml(row.id) + '" data-output-item="' + escapeHtml(row.output_item_id) + '">' +
      escapeHtml(row.code + " · " + row.name + " → " + itemLabel(row.output_item_id)) + '</option>'
    ).join("");
    if (boms.some((row) => row.id === selectedBom && row.status === "ACTIVE")) bomSelect.value = selectedBom;

    setOptions("#manufacturing-run-work-order", workOrders
      .filter((row) => row.status === "RELEASED" || row.status === "IN_PROGRESS")
      .map((row) => ({ id: row.id, label: row.order_number + " · " + row.status + " · " + (bomNames.get(row.bom_id) || row.bom_id) })),
      "Select released work order");

    $("#manufacturing-production-runs").innerHTML = productionRuns.length ? productionRuns.map((row) =>
      '<tr><td><b>' + escapeHtml(String(row.id || "").slice(0, 8)) + '</b></td><td>' +
      escapeHtml(workOrderNames.get(row.work_order_id) || row.work_order_id) + '</td><td>' +
      escapeHtml(row.start_time || "—") + '</td><td>' + escapeHtml(row.end_time || "—") +
      '</td><td class="amount">' + escapeHtml(row.actual_quantity) + '</td><td class="amount">' +
      escapeHtml(row.scrap_quantity) + '</td><td>' + escapeHtml(row.notes || "—") + '</td></tr>'
    ).join("") : '<tr><td colspan="7" class="empty-cell">' + (hasError("productionRuns") ? "Production run access unavailable." : "No production runs found.") + '</td></tr>';

    $("#manufacturing-machine-status").innerHTML = machineStatus.length ? machineStatus.map((row) =>
      '<tr><td>' + escapeHtml(row.recorded_at || "—") + '</td><td><b>' + escapeHtml(row.machine_id) +
      '</b></td><td><span class="status ' + (row.status === "RUNNING" ? "paid" : row.status === "FAULT" ? "pending" : "review") +
      '">' + escapeHtml(row.status) + '</span></td><td>' + escapeHtml(row.note || "—") + '</td></tr>'
    ).join("") : '<tr><td colspan="4" class="empty-cell">' + (hasError("machineStatus") ? "Machine status access unavailable." : "No machine status events found.") + '</td></tr>';

    if (errors.length) manufacturingMessage("Manufacturing data loaded with permission or endpoint limitations: " + errors.join(" · "), "error");
    else manufacturingMessage("Connected. Loaded " + boms.length + " BOM(s), " + workOrders.length + " work order(s), " + productionRuns.length + " production run(s) and " + machineStatus.length + " machine status event(s).", "success");
  }
  async function refreshPos() {
    if (!accessToken) return;
    const generation = sessionGeneration;
    posMessage("Loading POS registers, cashier sessions and sales…");
    const tasks = [
      ["registers", "/pos/registers"],
      ["sessions", "/pos/sessions"],
      ["sales", "/pos/sales"],
      ["branches", "/organization/branches"],
      ["warehouses", "/inventory/warehouses"],
      ["customers", "/crm/customers"],
      ["items", "/inventory/items"]
    ];
    const results = await Promise.all(tasks.map(async ([key, path]) => {
      try { return [key, await procurementRequest(path), null]; }
      catch (error) { return [key, null, error]; }
    }));
    if (generation !== sessionGeneration || !accessToken) return;
    const data = Object.fromEntries(results.map(([key, value]) => [key, value]));
    const errors = results.filter(([, , error]) => error).map(([key, , error]) => key + ": " + error.message);
    const hasError = (key) => errors.some((entry) => entry.startsWith(key + ":"));
    const registers = data.registers || [];
    const sessions = data.sessions || [];
    const sales = data.sales || [];
    const branches = data.branches || [];
    const warehouses = data.warehouses || [];
    const customers = data.customers || [];
    const items = data.items || [];
    const branchNames = new Map(branches.map((row) => [row.id, row.name || row.code || row.id]));
    const warehouseNames = new Map(warehouses.map((row) => [row.id, row.name || row.code || row.id]));
    const registerNames = new Map(registers.map((row) => [row.id, row.code + " · " + row.name]));
    const sessionNames = new Map(sessions.map((row) => [row.id, (registerNames.get(row.register_id) || row.register_id) + " · " + row.opened_at]));

    $("#pos-registers").innerHTML = registers.length ? registers.map((row) =>
      '<tr><td><b>' + escapeHtml(row.code) + '</b></td><td>' + escapeHtml(row.name) + '</td><td>' +
      escapeHtml(branchNames.get(row.branch_id) || row.branch_id) + '</td><td>' +
      escapeHtml(warehouseNames.get(row.warehouse_id) || row.warehouse_id) + '</td><td><span class="status ' +
      (row.is_active ? "paid" : "pending") + '">' + (row.is_active ? "Active" : "Inactive") + '</span></td></tr>'
    ).join("") : '<tr><td colspan="5" class="empty-cell">' + (hasError("registers") ? "POS register access unavailable." : "No POS registers found.") + '</td></tr>';

    $("#pos-sessions").innerHTML = sessions.length ? sessions.map((row) =>
      '<tr><td><b>' + escapeHtml(String(row.id || "").slice(0, 8)) + '</b></td><td>' +
      escapeHtml(registerNames.get(row.register_id) || row.register_id) + '</td><td>' +
      escapeHtml(row.opened_at || "—") + '</td><td class="amount">' + escapeHtml(row.opening_float) +
      '</td><td><span class="status ' + (row.status === "OPEN" ? "paid" : "pending") + '">' + escapeHtml(row.status) +
      '</span></td><td class="amount">' + escapeHtml(row.closing_cash || "—") + '</td><td>' +
      escapeHtml(row.closed_at || "—") + '</td></tr>'
    ).join("") : '<tr><td colspan="7" class="empty-cell">' + (hasError("sessions") ? "POS session access unavailable." : "No POS sessions found.") + '</td></tr>';

    $("#pos-sales").innerHTML = sales.length ? sales.map((row) =>
      '<tr><td><b>' + escapeHtml(row.sale_number) + '</b></td><td>' +
      escapeHtml(sessionNames.get(row.session_id) || row.session_id) + '</td><td>' + escapeHtml(row.currency) +
      '</td><td class="amount">' + escapeHtml(row.total_amount) + '</td><td><span class="status ' +
      (row.status === "COMPLETED" ? "paid" : "pending") + '">' + escapeHtml(row.status) + '</span></td><td>' +
      (row.status === "DRAFT" ? '<button class="table-action" type="button" data-complete-pos-sale="' + escapeHtml(row.id) + '" data-pos-total="' + escapeHtml(row.total_amount) + '">Complete cash sale</button>' : "—") +
      '</td></tr>'
    ).join("") : '<tr><td colspan="6" class="empty-cell">' + (hasError("sales") ? "POS sales access unavailable." : "No POS sales found.") + '</td></tr>';

    setOptions("#pos-register-branch", branches.filter((row) => row.is_active).map((row) => ({ id: row.id, label: row.code + " · " + row.name })), "Select active branch");
    setOptions("#pos-register-warehouse", warehouses.filter((row) => row.is_active).map((row) => ({ id: row.id, label: row.code + " · " + row.name })), "Select active warehouse");
    setOptions("#pos-open-register", registers.filter((row) => row.is_active).map((row) => ({ id: row.id, label: row.code + " · " + row.name })), "Select active register");
    const openSessions = sessions.filter((row) => row.status === "OPEN").map((row) => ({
      id: row.id,
      label: (registerNames.get(row.register_id) || row.register_id) + " · opened " + row.opened_at + " · float " + row.opening_float
    }));
    ["#pos-cash-session", "#pos-close-session", "#pos-sale-session"].forEach((selector) => setOptions(selector, openSessions, "Select open session"));
    setOptions("#pos-sale-customer", customers.filter((row) => row.is_active).map((row) => ({ id: row.id, label: row.code + " · " + row.name })), "Walk-in customer");
    setOptions("#pos-sale-item", items.filter((row) => row.is_active).map((row) => ({ id: row.id, label: row.sku + " · " + row.name })), "Select active item");

    if (errors.length) posMessage("POS data loaded with permission or endpoint limitations: " + errors.join(" · "), "error");
    else posMessage("Connected. Loaded " + registers.length + " register(s), " + sessions.length + " session(s) and " + sales.length + " sale(s).", "success");
  }
  async function refreshSettings() {
    if (!accessToken) return;
    const generation = sessionGeneration;
    settingsMessage("Loading session, branches and unit configuration…");
    const tasks = [
      ["me", "/me"],
      ["branches", "/organization/branches"],
      ["uoms", "/inventory/uom"],
      ["conversions", "/inventory/uom/conversions"],
      ["items", "/inventory/items"],
      ["warehouses", "/inventory/warehouses"]
    ];
    const results = await Promise.all(tasks.map(async ([key, path]) => {
      try { return [key, await procurementRequest(path), null]; }
      catch (error) { return [key, null, error]; }
    }));
    if (generation !== sessionGeneration || !accessToken) return;
    const data = Object.fromEntries(results.map(([key, value]) => [key, value]));
    const errors = results.filter(([, , error]) => error).map(([key, , error]) => key + ": " + error.message);
    const hasError = (key) => errors.some((entry) => entry.startsWith(key + ":"));
    const branches = data.branches || [];
    const uoms = data.uoms || [];
    const conversions = data.conversions || [];
    const items = data.items || [];
    const warehouses = data.warehouses || [];
    const warehouseNames = new Map(warehouses.map((row) => [row.id, row.name || row.code || row.id]));
    const uomNames = new Map(uoms.map((row) => [row.id, row.code + " · " + row.name]));
    const itemNames = new Map(items.map((row) => [row.id, row.sku + " · " + row.name]));

    const me = data.me;
    if (me) {
      $("#settings-user-id").value = me.user_id || "";
      $("#settings-tenant-id").value = me.tenant_id || "";
      const permissions = Array.isArray(me.permissions) ? me.permissions : [];
      $("#settings-permissions").textContent = permissions.length
        ? "Effective permissions (" + permissions.length + "): " + permissions.join(", ")
        : "Session authenticated but no permissions were returned.";
    } else {
      $("#settings-user-id").value = "Unavailable";
      $("#settings-tenant-id").value = "Unavailable";
      $("#settings-permissions").textContent = "Session details unavailable for this token.";
    }

    $("#settings-branch-list").innerHTML = branches.length ? branches.map((row) => {
      const assigned = (Array.isArray(row.warehouse_ids) ? row.warehouse_ids : []).map((id) => warehouseNames.get(id) || id);
      return '<tr><td><b>' + escapeHtml(row.code) + '</b></td><td>' + escapeHtml(row.name) + '</td><td>' +
        escapeHtml(row.address || "—") + '</td><td>' + escapeHtml(assigned.length ? assigned.join(", ") : "—") +
        '</td><td><span class="status ' + (row.is_active ? "paid" : "pending") + '">' + (row.is_active ? "Active" : "Inactive") + '</span></td></tr>';
    }).join("") : '<tr><td colspan="5" class="empty-cell">' + (hasError("branches") ? "Branch access unavailable." : "No branches found.") + '</td></tr>';

    $("#settings-uom-list").innerHTML = uoms.length ? uoms.map((row) =>
      '<tr><td><b>' + escapeHtml(row.code) + '</b></td><td>' + escapeHtml(row.name) + '</td><td>' +
      escapeHtml(row.dimension) + '</td><td><span class="status ' + (row.is_active ? "paid" : "pending") + '">' +
      (row.is_active ? "Active" : "Inactive") + '</span></td></tr>'
    ).join("") : '<tr><td colspan="4" class="empty-cell">' + (hasError("uoms") ? "Unit access unavailable." : "No units of measure found.") + '</td></tr>';

    $("#settings-conversion-list").innerHTML = conversions.length ? conversions.map((row) =>
      '<tr><td>' + escapeHtml(itemNames.get(row.item_id) || row.item_id) + '</td><td>' +
      escapeHtml(uomNames.get(row.from_uom_id) || row.from_uom_id) + '</td><td>' +
      escapeHtml(uomNames.get(row.to_uom_id) || row.to_uom_id) + '</td><td class="amount">' +
      escapeHtml(row.factor) + '</td></tr>'
    ).join("") : '<tr><td colspan="4" class="empty-cell">' + (hasError("conversions") ? "Conversion access unavailable." : "No item conversions found.") + '</td></tr>';

    setOptions("#settings-assign-branch", branches.filter((row) => row.is_active).map((row) => ({ id: row.id, label: row.code + " · " + row.name })), "Select active branch");
    setOptions("#settings-assign-warehouse", warehouses.filter((row) => row.is_active).map((row) => ({ id: row.id, label: row.code + " · " + row.name })), "Select active warehouse");
    setOptions("#settings-conversion-item", items.filter((row) => row.is_active).map((row) => ({ id: row.id, label: row.sku + " · " + row.name })), "Select active item");
    setOptions("#settings-conversion-from", uoms.filter((row) => row.is_active).map((row) => ({ id: row.id, label: row.code + " · " + row.name + " (" + row.dimension + ")" })), "Select source unit");
    setOptions("#settings-conversion-to", uoms.filter((row) => row.is_active).map((row) => ({ id: row.id, label: row.code + " · " + row.name + " (" + row.dimension + ")" })), "Select target unit");

    if (errors.length) settingsMessage("Settings loaded with permission or endpoint limitations: " + errors.join(" · "), "error");
    else settingsMessage("Connected. Loaded " + branches.length + " branch(es), " + uoms.length + " unit(s) and " + conversions.length + " conversion(s).", "success");
  }
  async function refreshSales() {
    if (!accessToken) return;
    const generation = sessionGeneration;
    salesMessage("Loading tenant-scoped customers, orders, inventory and shipments…");
    const tasks = [
      ["customers", "/crm/customers"],
      ["items", "/inventory/items"],
      ["warehouses", "/inventory/warehouses"],
      ["orders", "/sales/orders"],
      ["shipments", "/fulfillment/shipments"],
      ["salesReturns", "/sales/returns"]
    ];
    const results = await Promise.all(tasks.map(async ([key, path]) => {
      try { return [key, await procurementRequest(path), null]; }
      catch (error) { return [key, null, error]; }
    }));
    if (generation !== sessionGeneration || !accessToken) return;
    const data = Object.fromEntries(results.map(([key, value]) => [key, value]));
    const errors = results.filter(([, , error]) => error).map(([key, , error]) => key + ": " + error.message);
    const customers = data.customers || [];
    const items = data.items || [];
    const warehouses = data.warehouses || [];
    const orders = data.orders || [];
    const shipments = data.shipments || [];
    salesShipmentCache = shipments;
    const salesReturns = data.salesReturns || [];
    inventoryItemCache = items;
    salesOrderCache = orders;
    const customerNames = new Map(customers.map((row) => [row.id, row.name]));
    const itemNames = new Map(items.map((row) => [row.id, row.sku + " · " + row.name]));
    $("#sales-orders").innerHTML = orders.length ? orders.map((row) => '<tr><td><b>' + escapeHtml(row.order_number) + '</b></td><td>' + escapeHtml(row.customer_name || customerNames.get(row.customer_id) || row.customer_id) + '</td><td>' + escapeHtml(String((row.lines || []).length)) + '</td><td><span class="status ' + (row.status === "CONFIRMED" ? "paid" : "pending") + '">' + escapeHtml(row.status) + '</span></td><td>' + escapeHtml((row.created_at || "").slice(0, 10)) + '</td><td>' + (row.status === "DRAFT" ? '<button class="table-action" type="button" data-confirm-sales-order="' + escapeHtml(row.id) + '">Confirm</button>' : row.status === "CONFIRMED" ? '<button class="table-action" type="button" data-ship-sales-order="' + escapeHtml(row.id) + '">Create shipment</button>' : "—") + '</td></tr>').join("") : '<tr><td colspan="6" class="empty-cell">No sales orders found.</td></tr>';
    setOptions("#sales-customer", customers.filter((row) => row.is_active).map((row) => ({ id: row.id, label: row.code + " · " + row.name })), "Select customer");
    setOptions("#sales-item", items.filter((row) => row.is_active).map((row) => ({ id: row.id, label: row.sku + " · " + row.name + " (" + row.base_uom + ")" })), "Select inventory item");
    setOptions("#shipment-warehouse", warehouses.filter((row) => row.is_active).map((row) => ({ id: row.id, label: row.code + " · " + row.name })), "Select warehouse");
    const eligible = orders.filter((row) => row.status === "CONFIRMED" && (row.lines || []).some((line) => compareDecimals(line.quantity_remaining ?? line.quantity, "0") > 0)).map((row) => ({ id: row.id, label: row.order_number + " · " + (row.customer_name || customerNames.get(row.customer_id) || "") }));
    setOptions("#shipment-order", eligible, "Select confirmed order");
    setOptions("#sales-return-source", shipments.filter((row) => row.status === "POSTED").map((row) => ({ id: row.id, label: row.shipment_number })), "Select posted shipment");
    $("#sales-shipments").innerHTML = shipments.length ? shipments.map((row) => '<tr><td><b>' + escapeHtml(row.shipment_number) + '</b></td><td>' + escapeHtml(orders.find((order) => order.id === row.sales_order_id)?.order_number || row.sales_order_id) + '</td><td><span class="status ' + (row.status === "POSTED" ? "paid" : "pending") + '">' + escapeHtml(row.status) + '</span></td><td>' + escapeHtml((row.posted_at || "—").slice(0, 10)) + '</td><td>' + (row.status === "DRAFT" ? '<button class="table-action" type="button" data-post-shipment="' + escapeHtml(row.id) + '">Post shipment</button>' : "—") + '</td></tr>').join("") : '<tr><td colspan="5" class="empty-cell">No shipments found.</td></tr>';
    $("#sales-returns").innerHTML = salesReturns.length ? salesReturns.map((row) => '<tr><td><b>' + escapeHtml(row.return_number) + '</b></td><td>' + escapeHtml(row.shipment_id) + '</td><td><span class="status ' + (row.status === "POSTED" ? "paid" : "pending") + '">' + escapeHtml(row.status) + '</span></td><td>' + (row.status === "DRAFT" ? '<button class="table-action" type="button" data-post-sales-return="' + escapeHtml(row.id) + '">Post return</button>' : "—") + '</td></tr>').join("") : '<tr><td colspan="4" class="empty-cell">No sales returns found.</td></tr>';
    if (errors.length) salesMessage("Some records could not be loaded. " + errors.join(" · "), "error");
    else salesMessage("Connected. Loaded " + customers.length + " customers, " + orders.length + " sales orders, " + items.length + " inventory items and " + shipments.length + " shipments.", "success");
  }
  async function loadShipmentLines(orderId) {
    const select = $("#shipment-line");
    const order = salesOrderCache.find((row) => row.id === orderId);
    if (!order) { select.innerHTML = '<option value="">Choose a confirmed order first</option>'; return; }
    const lines = (order.lines || []).filter((line) => compareDecimals(line.quantity_remaining ?? line.quantity, "0") > 0);
    select.innerHTML = '<option value="">Select remaining order line</option>' + lines.map((line) => '<option value="' + escapeHtml(line.id) + '" data-remaining="' + escapeHtml(line.quantity_remaining ?? line.quantity) + '">' + escapeHtml("Line " + line.line_number + " · " + (itemNamesForSales(line.item_id) || line.description || line.item_id) + " · remaining " + (line.quantity_remaining ?? line.quantity)) + '</option>').join("");
    if (!lines.length) select.innerHTML = '<option value="">No remaining quantities</option>';
    const first = lines[0];
    if (first) $("#shipment-form [name=quantity]").value = first.quantity_remaining ?? first.quantity;
  }
  const itemNamesForSales = (itemId) => inventoryItemCache.find((row) => row.id === itemId)?.sku || "";
  function loadSalesReturnLines(shipmentId) {
    const select = $("#sales-return-line");
    const shipment = salesShipmentCache.find((row) => row.id === shipmentId);
    const lines = shipment?.lines || [];
    select.innerHTML = '<option value="">Select original shipment line</option>' + lines.map((line) =>
      '<option value="' + escapeHtml(line.id) + '">' + escapeHtml((line.item_id || "Item") + " · shipped " + line.quantity) + '</option>'
    ).join("");
    if (!lines.length) select.innerHTML = '<option value="">No shipment lines available</option>';
    if (lines[0]) select.value = lines[0].id;
  }
  function loadPurchaseReturnLines(receiptId) {
    const select = $("#purchase-return-line");
    const receipt = goodsReceiptCache.find((row) => row.id === receiptId);
    const lines = receipt?.lines || [];
    select.innerHTML = '<option value="">Select original goods receipt line</option>' + lines.map((line) =>
      '<option value="' + escapeHtml(line.id) + '">' + escapeHtml((line.item_id || "Item") + " · received " + line.quantity) + '</option>'
    ).join("");
    if (!lines.length) select.innerHTML = '<option value="">No goods receipt lines available</option>';
    if (lines[0]) select.value = lines[0].id;
  }
  async function refreshProcurement() {
    if (!accessToken) return;
    const generation = sessionGeneration;
    procurementMessage("Loading tenant-scoped procurement and inventory records…");
    const tasks = [
      ["suppliers", "/procurement/suppliers"],
      ["items", "/inventory/items"],
      ["warehouses", "/inventory/warehouses"],
      ["orders", "/procurement/purchase-orders"],
      ["receipts", "/procurement/goods-receipts"],
      ["purchaseReturns", "/procurement/returns"]
    ];
    const results = await Promise.all(tasks.map(async ([key, path]) => {
      try { return [key, await procurementRequest(path), null]; }
      catch (error) { return [key, null, error]; }
    }));
    if (generation !== sessionGeneration || !accessToken) return;
    const data = Object.fromEntries(results.map(([key, value]) => [key, value]));
    const errors = results.filter(([, , error]) => error).map(([key, , error]) => key + ": " + error.message);
    const suppliers = data.suppliers || [];
    const items = data.items || [];
    const warehouses = data.warehouses || [];
    const orders = data.orders || [];
    const receipts = data.receipts || [];
    goodsReceiptCache = receipts;
    const purchaseReturns = data.purchaseReturns || [];
    $("#suppliers").innerHTML = suppliers.length ? suppliers.map((row) => '<tr><td><b>' + escapeHtml(row.code) + '</b></td><td>' + escapeHtml(row.name) + '</td><td>' + escapeHtml(row.email || "—") + '</td><td><span class="status ' + (row.is_active ? "paid" : "pending") + '">' + (row.is_active ? "Active" : "Inactive") + '</span></td></tr>').join("") : '<tr><td colspan="4" class="empty-cell">' + (errors.some((e) => e.startsWith("suppliers:")) ? "Supplier access unavailable." : "No suppliers found.") + '</td></tr>';
    setOptions("#po-supplier", suppliers.filter((row) => row.is_active).map((row) => ({ id: row.id, label: row.code + " · " + row.name })), "Select supplier");
    setOptions("#po-item", items.filter((row) => row.is_active).map((row) => ({ id: row.id, label: row.sku + " · " + row.name + " (" + row.base_uom + ")" })), "Select inventory item");
    setOptions("#purchase-return-source", receipts.filter((row) => row.status === "POSTED").map((row) => ({ id: row.id, label: row.receipt_number })), "Select posted goods receipt");
    setOptions("#receipt-warehouse", warehouses.filter((row) => row.is_active).map((row) => ({ id: row.id, label: row.code + " · " + row.name })), "Select warehouse");
    purchaseOrderCache = orders;
    const supplierNames = new Map(suppliers.map((row) => [row.id, row.name]));
    $("#purchase-orders").innerHTML = orders.length ? orders.map((row) => '<tr><td><b>' + escapeHtml(row.order_number) + '</b></td><td>' + escapeHtml(supplierNames.get(row.supplier_id) || row.supplier_id) + '</td><td>' + escapeHtml(row.currency) + '</td><td><span class="status ' + (row.status === "RECEIVED" ? "paid" : row.status === "DRAFT" ? "pending" : "review") + '">' + escapeHtml(row.status) + '</span></td><td>' + escapeHtml((row.created_at || "").slice(0, 10)) + '</td><td>' + (row.status === "DRAFT" ? '<button class="table-action" type="button" data-approve-order="' + escapeHtml(row.id) + '">Approve</button>' : row.status === "APPROVED" || row.status === "PARTIALLY_RECEIVED" ? '<button class="table-action" type="button" data-receive-order="' + escapeHtml(row.id) + '">Receive</button>' : '—') + '</td></tr>').join("") : '<tr><td colspan="6" class="empty-cell">No purchase orders found.</td></tr>';
    const eligible = orders.filter((row) => row.status === "APPROVED" || row.status === "PARTIALLY_RECEIVED").map((row) => ({ id: row.id, label: row.order_number + " · " + row.status }));
    setOptions("#receipt-order", eligible, "Select approved order");
    $("#goods-receipts").innerHTML = receipts.length ? receipts.map((row) => '<tr><td><b>' + escapeHtml(row.receipt_number) + '</b></td><td>' + escapeHtml(row.purchase_order_id) + '</td><td><span class="status paid">' + escapeHtml(row.status) + '</span></td><td>' + escapeHtml((row.received_at || "").slice(0, 10)) + '</td></tr>').join("") : '<tr><td colspan="4" class="empty-cell">No goods receipts found.</td></tr>';
    $("#purchase-returns").innerHTML = purchaseReturns.length ? purchaseReturns.map((row) => '<tr><td><b>' + escapeHtml(row.return_number) + '</b></td><td>' + escapeHtml(row.goods_receipt_id) + '</td><td><span class="status ' + (row.status === "POSTED" ? "paid" : "pending") + '">' + escapeHtml(row.status) + '</span></td><td>' + (row.status === "DRAFT" ? '<button class="table-action" type="button" data-post-purchase-return="' + escapeHtml(row.id) + '">Post return</button>' : "—") + '</td></tr>').join("") : '<tr><td colspan="4" class="empty-cell">No purchase returns found.</td></tr>';
    if (errors.length) procurementMessage("Some records could not be loaded. " + errors.join(" · "), "error");
    else procurementMessage("Connected. Loaded " + suppliers.length + " suppliers, " + orders.length + " purchase orders, " + items.length + " inventory items and " + warehouses.length + " warehouses.", "success");
  }
  $("#overview-connect-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const candidate = $("#overview-token").value.trim();
    if (!candidate) return;
    // Clear any previous tenant's rows, caches and retry keys before switching identity.
    $("#procurement-disconnect").click();
    const generation = ++sessionGeneration;
    accessToken = candidate;
    overviewMessage("Verifying token, tenant membership and overview read permissions…");
    try {
      const me = await procurementRequest("/me");
      if (generation !== sessionGeneration || accessToken !== candidate) return;
      syncAuthState("Connected · " + String(me.user_id).slice(0, 8));
      $("#overview-token").value = "";
      await refreshOverview();
    } catch (error) {
      if (generation !== sessionGeneration || accessToken !== candidate) return;
      accessToken = "";
      $("#overview-token").value = "";
      clearAiSession();
      syncAuthState("Not connected");
      overviewMessage(error.message, "error");
    }
  });
  $("#overview-disconnect").addEventListener("click", () => $("#procurement-disconnect").click());
  $("#finance-connect-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const candidate = $("#finance-token").value.trim();
    if (!candidate) return;
    // Clear any previous tenant's rows, caches and retry keys before switching identity.
    $("#procurement-disconnect").click();
    const generation = ++sessionGeneration;
    accessToken = candidate;
    financeMessage("Verifying token and tenant authorization…");
    try {
      const me = await procurementRequest("/me");
      if (generation !== sessionGeneration || accessToken !== candidate) return;
      syncAuthState("Connected · " + String(me.user_id).slice(0, 8));
      clearTokenInputs();
      await refreshFinance();
    } catch (error) {
      if (generation !== sessionGeneration || accessToken !== candidate) return;
      accessToken = "";
      clearTokenInputs();
      syncAuthState("Not connected");
      clearAiSession();
      financeMessage(error.message, "error");
    }
  });
  $("#finance-disconnect").addEventListener("click", () => $("#procurement-disconnect").click());
  $("#sales-connect-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const candidate = $("#sales-token").value.trim();
    if (!candidate) return;
    // Clear any previous tenant's rows, caches and retry keys before switching identity.
    $("#procurement-disconnect").click();
    const generation = ++sessionGeneration;
    accessToken = candidate;
    salesMessage("Verifying token and tenant authorization…");
    try {
      const me = await procurementRequest("/me");
      if (generation !== sessionGeneration || accessToken !== candidate) return;
      syncAuthState("Connected · " + String(me.user_id).slice(0, 8));
      clearTokenInputs();
      await refreshSales();
      await refreshProcurement();
    } catch (error) {
      if (generation !== sessionGeneration || accessToken !== candidate) return;
      accessToken = "";
      clearTokenInputs();
      syncAuthState("Not connected");
      clearAiSession();
      salesMessage(error.message, "error");
    }
  });
  $("#inventory-connect-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const candidate = $("#inventory-token").value.trim();
    if (!candidate) return;
    // Clear any previous tenant's rows, caches and retry keys before switching identity.
    $("#procurement-disconnect").click();
    const generation = ++sessionGeneration;
    accessToken = candidate;
    inventoryMessage("Verifying token and tenant authorization…");
    try {
      const me = await procurementRequest("/me");
      if (generation !== sessionGeneration || accessToken !== candidate) return;
      syncAuthState("Connected · " + String(me.user_id).slice(0, 8));
      $("#inventory-token").value = "";
      await refreshInventory();
    } catch (error) {
      if (generation !== sessionGeneration || accessToken !== candidate) return;
      accessToken = "";
      $("#inventory-token").value = "";
      clearAiSession();
      inventoryMessage(error.message, "error");
    }
  });
  $("#inventory-disconnect").addEventListener("click", () => $("#procurement-disconnect").click());
  $("#customers-connect-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const candidate = $("#customers-token").value.trim();
    if (!candidate) return;
    // Clear any previous tenant's rows, caches and retry keys before switching identity.
    $("#procurement-disconnect").click();
    const generation = ++sessionGeneration;
    accessToken = candidate;
    customersMessage("Verifying token and tenant authorization…");
    try {
      const me = await procurementRequest("/me");
      if (generation !== sessionGeneration || accessToken !== candidate) return;
      syncAuthState("Connected · " + String(me.user_id).slice(0, 8));
      $("#customers-token").value = "";
      await refreshCustomers();
    } catch (error) {
      if (generation !== sessionGeneration || accessToken !== candidate) return;
      accessToken = "";
      $("#customers-token").value = "";
      clearAiSession();
      syncAuthState("Not connected");
      customersMessage(error.message, "error");
    }
  });
  $("#customers-disconnect").addEventListener("click", () => $("#procurement-disconnect").click());
  $("#reports-connect-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const candidate = $("#reports-token").value.trim();
    if (!candidate) return;
    // Clear any previous tenant's rows, caches and retry keys before switching identity.
    $("#procurement-disconnect").click();
    const generation = ++sessionGeneration;
    accessToken = candidate;
    reportsMessage("Verifying token and tenant authorization…");
    try {
      const me = await procurementRequest("/me");
      if (generation !== sessionGeneration || accessToken !== candidate) return;
      syncAuthState("Connected · " + String(me.user_id).slice(0, 8));
      $("#reports-token").value = "";
      await refreshReports();
    } catch (error) {
      if (generation !== sessionGeneration || accessToken !== candidate) return;
      accessToken = "";
      $("#reports-token").value = "";
      clearAiSession();
      syncAuthState("Not connected");
      reportsMessage(error.message, "error");
    }
  });
  $("#reports-disconnect").addEventListener("click", () => $("#procurement-disconnect").click());
  $("#settings-connect-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const candidate = $("#settings-token").value.trim();
    if (!candidate) return;
    // Clear any previous tenant's rows, caches and retry keys before switching identity.
    $("#procurement-disconnect").click();
    const generation = ++sessionGeneration;
    accessToken = candidate;
    settingsMessage("Verifying token, tenant membership and permissions…");
    try {
      const me = await procurementRequest("/me");
      if (generation !== sessionGeneration || accessToken !== candidate) return;
      syncAuthState("Connected · " + String(me.user_id).slice(0, 8));
      $("#settings-token").value = "";
      await refreshSettings();
    } catch (error) {
      if (generation !== sessionGeneration || accessToken !== candidate) return;
      accessToken = "";
      $("#settings-token").value = "";
      clearAiSession();
      syncAuthState("Not connected");
      settingsMessage(error.message, "error");
    }
  });
  $("#settings-disconnect").addEventListener("click", () => $("#procurement-disconnect").click());
  $("#pos-connect-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const candidate = $("#pos-token").value.trim();
    if (!candidate) return;
    // Clear any previous tenant's rows, caches and retry keys before switching identity.
    $("#procurement-disconnect").click();
    const generation = ++sessionGeneration;
    accessToken = candidate;
    posMessage("Verifying token, tenant membership and POS permissions…");
    try {
      const me = await procurementRequest("/me");
      if (generation !== sessionGeneration || accessToken !== candidate) return;
      syncAuthState("Connected · " + String(me.user_id).slice(0, 8));
      $("#pos-token").value = "";
      await refreshPos();
    } catch (error) {
      if (generation !== sessionGeneration || accessToken !== candidate) return;
      accessToken = "";
      $("#pos-token").value = "";
      clearAiSession();
      syncAuthState("Not connected");
      posMessage(error.message, "error");
    }
  });
  $("#pos-disconnect").addEventListener("click", () => $("#procurement-disconnect").click());
  $("#manufacturing-connect-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const candidate = $("#manufacturing-token").value.trim();
    if (!candidate) return;
    // Clear any previous tenant's rows, caches and retry keys before switching identity.
    $("#procurement-disconnect").click();
    const generation = ++sessionGeneration;
    accessToken = candidate;
    manufacturingMessage("Verifying token, tenant membership and manufacturing permissions…");
    try {
      const me = await procurementRequest("/me");
      if (generation !== sessionGeneration || accessToken !== candidate) return;
      syncAuthState("Connected · " + String(me.user_id).slice(0, 8));
      $("#manufacturing-token").value = "";
      await refreshManufacturing();
    } catch (error) {
      if (generation !== sessionGeneration || accessToken !== candidate) return;
      accessToken = "";
      $("#manufacturing-token").value = "";
      clearAiSession();
      syncAuthState("Not connected");
      manufacturingMessage(error.message, "error");
    }
  });
  $("#manufacturing-disconnect").addEventListener("click", () => $("#procurement-disconnect").click());
  $("#people-connect-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const candidate = $("#people-token").value.trim();
    if (!candidate) return;
    // Clear any previous tenant's rows, caches and retry keys before switching identity.
    $("#procurement-disconnect").click();
    const generation = ++sessionGeneration;
    accessToken = candidate;
    peopleMessage("Verifying token, tenant membership and people permissions…");
    try {
      const me = await procurementRequest("/me");
      if (generation !== sessionGeneration || accessToken !== candidate) return;
      syncAuthState("Connected · " + String(me.user_id).slice(0, 8));
      $("#people-token").value = "";
      await refreshPeople();
    } catch (error) {
      if (generation !== sessionGeneration || accessToken !== candidate) return;
      accessToken = "";
      $("#people-token").value = "";
      clearAiSession();
      syncAuthState("Not connected");
      peopleMessage(error.message, "error");
    }
  });
  $("#people-disconnect").addEventListener("click", () => $("#procurement-disconnect").click());
  $("#treasury-connect-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const candidate = $("#treasury-token").value.trim();
    if (!candidate) return;
    // Clear any previous tenant's rows, caches and retry keys before switching identity.
    $("#procurement-disconnect").click();
    const generation = ++sessionGeneration;
    accessToken = candidate;
    treasuryMessage("Verifying token, tenant membership and treasury permissions…");
    try {
      const me = await procurementRequest("/me");
      if (generation !== sessionGeneration || accessToken !== candidate) return;
      syncAuthState("Connected · " + String(me.user_id).slice(0, 8));
      $("#treasury-token").value = "";
      await refreshTreasury();
    } catch (error) {
      if (generation !== sessionGeneration || accessToken !== candidate) return;
      accessToken = "";
      $("#treasury-token").value = "";
      clearAiSession();
      syncAuthState("Not connected");
      treasuryMessage(error.message, "error");
    }
  });
  $("#treasury-disconnect").addEventListener("click", () => $("#procurement-disconnect").click());
  $("#treasury-refresh").addEventListener("click", refreshTreasury);
  $("#integrations-connect-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const candidate = $("#integrations-token").value.trim();
    if (!candidate) return;
    // Clear any previous tenant's rows, caches and retry keys before switching identity.
    $("#procurement-disconnect").click();
    const generation = ++sessionGeneration;
    accessToken = candidate;
    integrationsMessage("Verifying token, tenant membership and outbox permissions…");
    try {
      const me = await procurementRequest("/me");
      if (generation !== sessionGeneration || accessToken !== candidate) return;
      syncAuthState("Connected · " + String(me.user_id).slice(0, 8));
      $("#integrations-token").value = "";
      await refreshIntegrations();
    } catch (error) {
      if (generation !== sessionGeneration || accessToken !== candidate) return;
      accessToken = "";
      $("#integrations-token").value = "";
      clearAiSession();
      syncAuthState("Not connected");
      integrationsMessage(error.message, "error");
    }
  });
  $("#integrations-disconnect").addEventListener("click", () => $("#procurement-disconnect").click());
  $("#integrations-refresh").addEventListener("click", refreshIntegrations);
  $("#sales-refresh").addEventListener("click", refreshSales);
  $("#finance-refresh").addEventListener("click", refreshFinance);
  $("#inventory-refresh").addEventListener("click", refreshInventory);
  $("#customers-refresh").addEventListener("click", refreshCustomers);
  $("#reports-refresh").addEventListener("click", refreshReports);
  $("#reports-filter-form").addEventListener("submit", (event) => { event.preventDefault(); void refreshReports(); });
  $("#settings-refresh").addEventListener("click", refreshSettings);
  $("#pos-refresh").addEventListener("click", refreshPos);
  $("#manufacturing-refresh").addEventListener("click", refreshManufacturing);
  $("#people-refresh").addEventListener("click", refreshPeople);
  $("#procurement-connect-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const candidate = $("#procurement-token").value.trim();
    if (!candidate) return;
    // Clear any previous tenant's rows, caches and retry keys before switching identity.
    $("#procurement-disconnect").click();
    const generation = ++sessionGeneration;
    accessToken = candidate;
    procurementMessage("Verifying token and tenant authorization…");
    try {
      const me = await procurementRequest("/me");
      if (generation !== sessionGeneration || accessToken !== candidate) return;
      syncAuthState("Connected · " + String(me.user_id).slice(0, 8));
      clearTokenInputs();
      await refreshProcurement();
      await refreshSales();
    } catch (error) {
      if (generation !== sessionGeneration || accessToken !== candidate) return;
      accessToken = "";
      clearTokenInputs();
      syncAuthState("Not connected");
      clearAiSession();
      procurementMessage(error.message, "error");
    }
  });
  $("#sales-disconnect").addEventListener("click", () => $("#procurement-disconnect").click());
  $("#procurement-disconnect").addEventListener("click", () => {
    sessionGeneration += 1;
    purchaseOrderLineRequest += 1;
    accessToken = "";
    purchaseOrderCache = [];
    clearAiSession();
    $("#overview-token").value = "";
    resetOverview();
    $("#procurement-token").value = "";
    $("#sales-token").value = "";
    $("#finance-token").value = "";
    $("#inventory-token").value = "";
    $("#customers-token").value = "";
    $("#reports-token").value = "";
    $("#settings-token").value = "";
    $("#pos-token").value = "";
    $("#manufacturing-token").value = "";
    $("#people-token").value = "";
    $("#treasury-token").value = "";
    $("#integrations-token").value = "";
    syncAuthState("Not connected");
    $("#people-employees").innerHTML = '<tr><td colspan="7" class="empty-cell">Connect to load employees.</td></tr>';
    $("#people-attendance").innerHTML = '<tr><td colspan="5" class="empty-cell">Connect to load attendance entries.</td></tr>';
    $("#people-departments").innerHTML = '<tr><td colspan="4" class="empty-cell">Connect to load departments.</td></tr>';
    $("#people-attendance-employee").innerHTML = '<option value="">Connect to load active employees</option>';
    $("#people-department-parent").innerHTML = '<option value="">No parent</option>';
    ["#people-employee-form", "#people-attendance-form", "#people-department-form"].forEach((selector) => { const form = $(selector); form.reset(); clearRequestKey(form); });
    $("#manufacturing-boms").innerHTML = '<tr><td colspan="7" class="empty-cell">Connect to load bills of material.</td></tr>';
    $("#manufacturing-work-orders").innerHTML = '<tr><td colspan="8" class="empty-cell">Connect to load work orders.</td></tr>';
    $("#manufacturing-production-runs").innerHTML = '<tr><td colspan="7" class="empty-cell">Connect to load production runs.</td></tr>';
    $("#manufacturing-machine-status").innerHTML = '<tr><td colspan="4" class="empty-cell">Connect to load machine status events.</td></tr>';
    ["#manufacturing-bom-output", "#manufacturing-bom-component", "#manufacturing-wo-bom", "#manufacturing-run-work-order"].forEach((selector) => { $(selector).innerHTML = '<option value="">Connect to load options</option>'; });
    ["#manufacturing-bom-form", "#manufacturing-work-order-form", "#manufacturing-production-run-form", "#manufacturing-machine-status-form"].forEach((selector) => { const form = $(selector); form.reset(); clearRequestKey(form); });
    $("#pos-registers").innerHTML = '<tr><td colspan="5" class="empty-cell">Connect to load registers.</td></tr>';
    $("#pos-sessions").innerHTML = '<tr><td colspan="7" class="empty-cell">Connect to load sessions.</td></tr>';
    $("#pos-sales").innerHTML = '<tr><td colspan="6" class="empty-cell">Connect to load POS sales.</td></tr>';
    ["#pos-register-branch", "#pos-register-warehouse", "#pos-open-register", "#pos-cash-session", "#pos-close-session", "#pos-sale-session", "#pos-sale-customer", "#pos-sale-item"].forEach((selector) => { $(selector).innerHTML = '<option value="">Connect to load options</option>'; });
    ["#pos-register-form", "#pos-open-session-form", "#pos-cash-movement-form", "#pos-close-session-form", "#pos-sale-form"].forEach((selector) => { const form = $(selector); form.reset(); clearRequestKey(form); });
    $("#settings-user-id").value = "Not connected";
    $("#settings-tenant-id").value = "Not connected";
    $("#settings-permissions").textContent = "Connect to inspect effective permissions for this session.";
    $("#settings-branch-list").innerHTML = '<tr><td colspan="5" class="empty-cell">Connect to load branches.</td></tr>';
    $("#settings-uom-list").innerHTML = '<tr><td colspan="4" class="empty-cell">Connect to load units of measure.</td></tr>';
    $("#settings-conversion-list").innerHTML = '<tr><td colspan="4" class="empty-cell">Connect to load conversions.</td></tr>';
    ["#settings-assign-branch", "#settings-assign-warehouse", "#settings-conversion-item", "#settings-conversion-from", "#settings-conversion-to"].forEach((selector) => { $(selector).innerHTML = '<option value="">Connect to load options</option>'; });
    ["#settings-branch-form", "#settings-uom-form", "#settings-branch-assign-form", "#settings-conversion-form"].forEach((selector) => { const form = $(selector); form.reset(); clearRequestKey(form); });
    $("#customers-list").innerHTML = '<tr><td colspan="7" class="empty-cell">Connect to load customers.</td></tr>';
    $("#crm-leads").innerHTML = '<tr><td colspan="5" class="empty-cell">Connect to load leads.</td></tr>';
    $("#crm-contacts").innerHTML = '<tr><td colspan="5" class="empty-cell">Connect to load contacts.</td></tr>';
    $("#crm-opportunities").innerHTML = '<tr><td colspan="5" class="empty-cell">Connect to load opportunities.</td></tr>';
    $("#crm-campaigns").innerHTML = '<tr><td colspan="5" class="empty-cell">Connect to load campaigns.</td></tr>';
    ["#customers-create-form", "#crm-lead-form", "#crm-contact-form", "#crm-opportunity-form", "#crm-campaign-form"].forEach((selector) => { const form = $(selector); form.reset(); clearRequestKey(form); });
    $("#report-trial-balance").innerHTML = '<tr><td colspan="9" class="empty-cell">Connect to load the trial balance.</td></tr>';
    $("#report-income-statement").innerHTML = '<tr><td colspan="5" class="empty-cell">Connect to load the income statement.</td></tr>';
    $("#report-balance-sheet").innerHTML = '<tr><td colspan="5" class="empty-cell">Connect to load the balance sheet.</td></tr>';
    $("#report-receivables-aging").innerHTML = '<tr><td colspan="8" class="empty-cell">Connect to load receivables aging.</td></tr>';
    $("#report-payables-aging").innerHTML = '<tr><td colspan="8" class="empty-cell">Connect to load payables aging.</td></tr>';
    $("#report-posting-issues").innerHTML = '<tr><td colspan="5" class="empty-cell">Connect to load posting integrity results.</td></tr>';
    ["#report-trial-totals", "#report-income-totals", "#report-balance-totals", "#report-receivables-totals", "#report-payables-totals"].forEach((selector) => { $(selector).textContent = ""; });
    $("#report-posting-status").textContent = "Connect to run posting integrity checks.";
    $("#report-posting-status").className = "procurement-message";
    $("#reports-filter-form").reset();
    clearRequestKey($("#reports-filter-form"));
    $("#inventory-items").innerHTML = '<tr><td colspan="6" class="empty-cell">Connect to load inventory items.</td></tr>';
    $("#inventory-warehouses").innerHTML = '<tr><td colspan="4" class="empty-cell">Connect to load warehouses.</td></tr>';
    $("#inventory-balances").innerHTML = '<tr><td colspan="5" class="empty-cell">Connect to load stock balances.</td></tr>';
    $("#inventory-movements").innerHTML = '<tr><td colspan="6" class="empty-cell">Connect to load stock movements.</td></tr>';
    $("#inventory-adjustments").innerHTML = '<tr><td colspan="6" class="empty-cell">Connect to load stock adjustments.</td></tr>';
    $("#inventory-transfers").innerHTML = '<tr><td colspan="6" class="empty-cell">Connect to load stock transfers.</td></tr>';
    ["#inventory-adjustment-warehouse", "#inventory-adjustment-item", "#inventory-transfer-source", "#inventory-transfer-target", "#inventory-transfer-item"].forEach((selector) => $(selector).innerHTML = '<option value="">Connect to load options</option>');
    ["#inventory-item-form", "#inventory-warehouse-form", "#inventory-adjustment-form", "#inventory-transfer-form"].forEach((selector) => { const form = $(selector); form.reset(); clearRequestKey(form); });
    $("#finance-sales-invoices").innerHTML = '<tr><td colspan="7" class="empty-cell">Connect to load invoices.</td></tr>';
    $("#finance-supplier-invoices").innerHTML = '<tr><td colspan="7" class="empty-cell">Connect to load invoices.</td></tr>';
    $("#finance-customer-receipts").innerHTML = '<tr><td colspan="5" class="empty-cell">Connect to load receipts.</td></tr>';
    $("#finance-supplier-payments").innerHTML = '<tr><td colspan="5" class="empty-cell">Connect to load payments.</td></tr>';
    $("#finance-advances").innerHTML = '<tr><td colspan="5" class="empty-cell">Connect to load supplier advances.</td></tr>';
    ["#finance-sales-invoice-form", "#finance-supplier-invoice-form", "#finance-customer-receipt-form", "#finance-supplier-payment-form", "#finance-sales-invoice-post-form", "#finance-supplier-invoice-post-form", "#finance-customer-receipt-post-form", "#finance-supplier-payment-post-form", "#finance-advance-request-form", "#finance-advance-pay-form", "#finance-advance-apply-form"].forEach((selector) => { const form = $(selector); form.reset(); clearRequestKey(form); });
    document.querySelectorAll("[data-finance-period], [data-finance-account], [data-finance-bank], [data-finance-document], [data-finance-invoice], #finance-advance-supplier, #finance-advance-pay-id, #finance-advance-apply-id, #finance-advance-invoice-id").forEach((select) => { select.innerHTML = '<option value="">Reconnect to load tenant options</option>'; });
    $("#suppliers").innerHTML = '<tr><td colspan="4" class="empty-cell">Connect to load tenant records.</td></tr>';
    $("#purchase-orders").innerHTML = '<tr><td colspan="6" class="empty-cell">Connect to load tenant records.</td></tr>';
    $("#goods-receipts").innerHTML = '<tr><td colspan="4" class="empty-cell">Connect to load tenant records.</td></tr>';
    ["#po-supplier", "#po-item", "#receipt-order", "#receipt-line", "#receipt-warehouse"].forEach((selector) => $(selector).innerHTML = '<option value="">Connect to load options</option>');
    ["#supplier-form", "#purchase-order-form", "#goods-receipt-form"].forEach((selector) => { const form = $(selector); form.reset(); clearRequestKey(form); });
    salesOrderCache = [];
    inventoryItemCache = [];
    salesShipmentCache = [];
    goodsReceiptCache = [];
    ["#sales-return-source", "#sales-return-line", "#purchase-return-source", "#purchase-return-line"].forEach((selector) => { $(selector).innerHTML = '<option value="">Reconnect to load source documents</option>'; });
    $("#sales-orders").innerHTML = '<tr><td colspan="6" class="empty-cell">Connect to load sales orders.</td></tr>';
    $("#sales-shipments").innerHTML = '<tr><td colspan="5" class="empty-cell">Connect to load shipments.</td></tr>';
    $("#sales-returns").innerHTML = '<tr><td colspan="4" class="empty-cell">Connect to load returns.</td></tr>';
    $("#purchase-returns").innerHTML = '<tr><td colspan="4" class="empty-cell">Connect to load returns.</td></tr>';
    ["#sales-return-form", "#purchase-return-form"].forEach((selector) => { const form = $(selector); form.reset(); clearRequestKey(form); });
    ["#sales-customer", "#sales-item", "#shipment-order", "#shipment-line", "#shipment-warehouse"].forEach((selector) => $(selector).innerHTML = '<option value="">Connect to load options</option>');
    ["#customer-form", "#sales-order-form", "#shipment-form"].forEach((selector) => { const form = $(selector); form.reset(); clearRequestKey(form); });
    syncAuthState("Not connected");
    clearTokenInputs();
    salesMessage("Disconnected. The access token and sales records were cleared from page memory.");

    overviewMessage("Disconnected. The access token and overview data were cleared from page memory.");

    procurementMessage("Disconnected. The access token and tenant records were cleared from page memory.");

    inventoryMessage("Disconnected. The access token and inventory records were cleared from page memory.");

    customersMessage("Disconnected. The access token and customer records were cleared from page memory.");

    reportsMessage("Disconnected. The access token and report results were cleared from page memory.");

    settingsMessage("Disconnected. The access token and workspace settings were cleared from page memory.");

    posMessage("Disconnected. The access token and POS records were cleared from page memory.");

    manufacturingMessage("Disconnected. The access token and manufacturing records were cleared from page memory.");

    peopleMessage("Disconnected. The access token and people records were cleared from page memory.");

    $("#treasury-accounts").innerHTML = '<tr><td colspan="6" class="empty-cell">Connect to load bank accounts.</td></tr>';
    $("#treasury-statements").innerHTML = '<tr><td colspan="7" class="empty-cell">Connect to load statement lines.</td></tr>';
    resetTreasuryReconMatches();
    ["#treasury-map-bank", "#treasury-map-ledger", "#treasury-statement-bank", "#treasury-recon-bank"].forEach((selector) => { $(selector).innerHTML = '<option value="">Connect to load options</option>'; });
    ["#treasury-account-form", "#treasury-map-form", "#treasury-statement-form", "#treasury-reconciliation-form"].forEach((selector) => { const form = $(selector); form.reset(); clearRequestKey(form); });
    treasuryMessage("Disconnected. The access token and treasury records were cleared from page memory.");

    $("#integrations-outbox").innerHTML = '<tr><td colspan="7" class="empty-cell">Connect to load unpublished outbox events.</td></tr>';
    integrationsMessage("Disconnected. The access token and outbox records were cleared from page memory.");
  });
  $("#procurement-refresh").addEventListener("click", refreshProcurement);
  $("#receipt-order").addEventListener("change", (event) => loadPurchaseOrderLines(event.target.value));
  $("#sales-return-source").addEventListener("change", (event) => loadSalesReturnLines(event.target.value));
  $("#purchase-return-source").addEventListener("change", (event) => loadPurchaseReturnLines(event.target.value));
  $("#sales-customer").addEventListener("change", () => {});
  $("#shipment-order").addEventListener("change", (event) => loadShipmentLines(event.target.value));
  $("#shipment-line").addEventListener("change", (event) => {
    const remaining = event.target.selectedOptions[0]?.dataset.remaining;
    if (remaining) $("#shipment-form [name=quantity]").value = remaining;
  });
  $("#sales-orders").addEventListener("click", async (event) => {
    const confirm = event.target.closest("[data-confirm-sales-order]");
    const ship = event.target.closest("[data-ship-sales-order]");
    if (ship) {
      $("#shipment-order").value = ship.dataset.shipSalesOrder;
      await loadShipmentLines(ship.dataset.shipSalesOrder);
      $("#shipment-order").scrollIntoView({ behavior: "smooth", block: "center" });
    }
    if (confirm) {
      confirm.disabled = true;
      confirm.dataset.requestKey ||= idempotencyKey();
      try {
        await procurementRequest("/sales/orders/" + encodeURIComponent(confirm.dataset.confirmSalesOrder) + "/confirm", { method: "POST", mutate: true, idempotencyKey: confirm.dataset.requestKey });
        delete confirm.dataset.requestKey;
        salesMessage("Sales order confirmed. You can now create a shipment.", "success");
        await refreshSales();
      } catch (error) { salesMessage(error.message, "error"); confirm.disabled = false; }
    }
  });
  $("#sales-returns").addEventListener("click", async (event) => {
    const post = event.target.closest("[data-post-sales-return]");
    if (!post) return;
    post.disabled = true;
    post.dataset.requestKey ||= idempotencyKey();
    try {
      await procurementRequest("/sales/returns/" + encodeURIComponent(post.dataset.postSalesReturn) + "/post", { method: "POST", mutate: true, idempotencyKey: post.dataset.requestKey });
      delete post.dataset.requestKey;
      salesMessage("Sales return posted; returned stock movement committed.", "success");
      await refreshSales();
    } catch (error) { salesMessage(error.message, "error"); post.disabled = false; }
  });
  $("#sales-shipments").addEventListener("click", async (event) => {
    const post = event.target.closest("[data-post-shipment]");
    if (!post) return;
    post.disabled = true;
    post.dataset.requestKey ||= idempotencyKey();
    try {
      const result = await procurementRequest("/fulfillment/shipments/" + encodeURIComponent(post.dataset.postShipment) + "/post", { method: "POST", mutate: true, idempotencyKey: post.dataset.requestKey });
      delete post.dataset.requestKey;
      salesMessage("Shipment posted. " + (result.line_count || "Stock") + " line(s) processed; outbound inventory movements committed.", "success");
      await refreshSales();
    } catch (error) { salesMessage(error.message, "error"); post.disabled = false; }
  });
  const bindCustomerForm = (selector, message, refresh) => {
    $(selector).addEventListener("submit", async (event) => {
      event.preventDefault();
      const formElement = event.currentTarget, submit = formElement.querySelector('[type="submit"]'), form = new FormData(formElement);
      const body = { code: String(form.get("code")).trim(), name: String(form.get("name")).trim(), email: String(form.get("email") || "").trim() || null, phone: String(form.get("phone") || "").trim() || null, tax_identifier: null, credit_limit: String(form.get("credit_limit") || "0").trim(), currency: String(form.get("currency") || "MMK").trim().toUpperCase() };
      submit.disabled = true;
      try {
        const result = await procurementRequest("/crm/customers", { method: "POST", mutate: true, body, idempotencyKey: requestKeyFor(formElement, body) });
        clearRequestKey(formElement); formElement.reset();
        message("Customer " + result.code + " created.", "success");
        await refresh();
      } catch (error) { message(error.message, "error"); }
      finally { submit.disabled = false; }
    });
  };
  bindCustomerForm("#customer-form", salesMessage, refreshSales);
  bindCustomerForm("#customers-create-form", customersMessage, refreshCustomers);
  const bindSettingsForm = (selector, endpoint, buildBody, successLabel) => {
    $(selector).addEventListener("submit", async (event) => {
      event.preventDefault();
      const formElement = event.currentTarget;
      const submit = formElement.querySelector('[type="submit"]');
      const form = new FormData(formElement);
      const body = buildBody(form);
      submit.disabled = true;
      try {
        const result = await procurementRequest(endpoint, { method: "POST", mutate: true, body, idempotencyKey: requestKeyFor(formElement, body) });
        clearRequestKey(formElement);
        formElement.reset();
        settingsMessage(successLabel + " " + (result.code || result.advance_number || result.id || "") + ".", "success");
        await refreshSettings();
      } catch (error) { settingsMessage(error.message, "error"); }
      finally { submit.disabled = false; }
    });
  };
  bindSettingsForm("#settings-branch-form", "/organization/branches", (form) => ({
    code: String(form.get("code") || "").trim(),
    name: String(form.get("name") || "").trim(),
    address: String(form.get("address") || "").trim() || null
  }), "Branch created:");
  bindSettingsForm("#settings-uom-form", "/inventory/uom", (form) => ({
    code: String(form.get("code") || "").trim(),
    name: String(form.get("name") || "").trim(),
    dimension: String(form.get("dimension") || "COUNT")
  }), "Unit of measure created:");
  bindSettingsForm("#settings-conversion-form", "/inventory/uom/conversions", (form) => ({
    item_id: String(form.get("item_id") || ""),
    from_uom_id: String(form.get("from_uom_id") || ""),
    to_uom_id: String(form.get("to_uom_id") || ""),
    factor: String(form.get("factor") || "").trim()
  }), "Item conversion created:");
  $("#settings-branch-assign-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const formElement = event.currentTarget;
    const submit = formElement.querySelector('[type="submit"]');
    const form = new FormData(formElement);
    const branchId = String(form.get("branch_id") || "");
    const warehouseId = String(form.get("warehouse_id") || "");
    const body = { branch_id: branchId, warehouse_id: warehouseId };
    submit.disabled = true;
    try {
      await procurementRequest("/organization/branches/" + encodeURIComponent(branchId) + "/warehouses/" + encodeURIComponent(warehouseId), { method: "POST", mutate: true, idempotencyKey: requestKeyFor(formElement, body) });
      clearRequestKey(formElement);
      settingsMessage("Warehouse assigned to branch.", "success");
      await refreshSettings();
    } catch (error) { settingsMessage(error.message, "error"); }
    finally { submit.disabled = false; }
  });
  const bindPosForm = (selector, endpointFor, buildBody, successLabel) => {
    $(selector).addEventListener("submit", async (event) => {
      event.preventDefault();
      const formElement = event.currentTarget;
      const submit = formElement.querySelector('[type="submit"]');
      const form = new FormData(formElement);
      const body = buildBody(form);
      submit.disabled = true;
      try {
        const endpoint = endpointFor(form);
        const result = await procurementRequest(endpoint, { method: "POST", mutate: true, body, idempotencyKey: requestKeyFor(formElement, body, "POST " + endpoint) });
        clearRequestKey(formElement);
        formElement.reset();
        const label = result.code || result.sale_number || result.id || result.session_id || "";
        posMessage(successLabel + " " + label + (result.expected_cash ? " · expected cash " + result.expected_cash + " · variance " + result.cash_variance : "") + ".", "success");
        await refreshPos();
      } catch (error) { posMessage(error.message, "error"); }
      finally { submit.disabled = false; }
    });
  };
  bindPosForm("#pos-register-form", () => "/pos/registers", (form) => ({
    branch_id: String(form.get("branch_id") || ""),
    warehouse_id: String(form.get("warehouse_id") || ""),
    code: String(form.get("code") || "").trim(),
    name: String(form.get("name") || "").trim()
  }), "POS register created:");
  bindPosForm("#pos-open-session-form", () => "/pos/sessions", (form) => ({
    register_id: String(form.get("register_id") || ""),
    opening_float: String(form.get("opening_float") || "0").trim() || "0"
  }), "Cashier session opened:");
  bindPosForm("#pos-cash-movement-form", (form) => "/pos/sessions/" + encodeURIComponent(String(form.get("session_id") || "")) + "/cash-movements", (form) => ({
    movement_type: String(form.get("movement_type") || "CASH_IN"),
    amount: String(form.get("amount") || "").trim(),
    note: String(form.get("note") || "").trim() || null
  }), "Cash movement recorded:");
  bindPosForm("#pos-close-session-form", (form) => "/pos/sessions/" + encodeURIComponent(String(form.get("session_id") || "")) + "/close", (form) => ({
    closing_cash: String(form.get("closing_cash") || "").trim(),
    note: String(form.get("note") || "").trim() || null
  }), "Cashier session closed:");
  bindPosForm("#pos-sale-form", () => "/pos/sales", (form) => ({
    session_id: String(form.get("session_id") || ""),
    customer_id: String(form.get("customer_id") || "") || null,
    sale_number: String(form.get("sale_number") || "").trim(),
    currency: String(form.get("currency") || "MMK").trim().toUpperCase(),
    tax_amount: String(form.get("tax_amount") || "0").trim() || "0",
    lines: [{
      item_id: String(form.get("item_id") || ""),
      quantity: String(form.get("quantity") || "").trim(),
      unit_price: String(form.get("unit_price") || "").trim(),
      discount_amount: String(form.get("discount_amount") || "0").trim() || "0"
    }]
  }), "POS sale draft created:");
  $("#pos-sales").addEventListener("click", async (event) => {
    const button = event.target.closest("[data-complete-pos-sale]");
    if (!button) return;
    button.disabled = true;
    const saleId = button.dataset.completePosSale;
    try {
      if (!button.dataset.tenderId) {
        button.dataset.tenderKey ||= idempotencyKey();
        const tender = await procurementRequest("/pos/sales/" + encodeURIComponent(saleId) + "/tenders", {
          method: "POST", mutate: true, idempotencyKey: button.dataset.tenderKey,
          body: { tender_type: "CASH", amount: button.dataset.posTotal, reference: null }
        });
        button.dataset.tenderId = tender.id;
        delete button.dataset.tenderKey;
        button.textContent = "Retry cash tender acceptance";
      }
      button.dataset.acceptKey ||= idempotencyKey();
      const result = await procurementRequest("/pos/tenders/" + encodeURIComponent(button.dataset.tenderId) + "/accept", {
        method: "POST", mutate: true, idempotencyKey: button.dataset.acceptKey
      });
      delete button.dataset.acceptKey;
      delete button.dataset.tenderId;
      posMessage(result.stock_consumed ? "Sale " + saleId + " completed and stock issued from the register warehouse." : "Cash tender accepted; sale remains draft until fully paid.", "success");
      await refreshPos();
    } catch (error) {
      if (!button.dataset.tenderId) {
        // Keep the tender key when creation failed because the server may have committed it.
      }
      posMessage(error.message, "error");
      button.disabled = false;
    }
  });
  $("#manufacturing-bom-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const formElement = event.currentTarget;
    const submit = formElement.querySelector('[type="submit"]');
    const form = new FormData(formElement);
    const body = {
      code: String(form.get("code") || "").trim(),
      name: String(form.get("name") || "").trim(),
      output_item_id: String(form.get("output_item_id") || ""),
      output_quantity: String(form.get("output_quantity") || "").trim(),
      lines: [{
        component_item_id: String(form.get("component_item_id") || ""),
        quantity: String(form.get("quantity") || "").trim(),
        scrap_percent: String(form.get("scrap_percent") || "0").trim() || "0"
      }]
    };
    submit.disabled = true;
    try {
      const result = await procurementRequest("/manufacturing/boms", { method: "POST", mutate: true, body, idempotencyKey: requestKeyFor(formElement, body) });
      clearRequestKey(formElement);
      formElement.reset();
      manufacturingMessage("BOM " + result.code + " saved as DRAFT with " + result.line_count + " component line(s).", "success");
      await refreshManufacturing();
    } catch (error) { manufacturingMessage(error.message, "error"); }
    finally { submit.disabled = false; }
  });
  $("#manufacturing-work-order-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const formElement = event.currentTarget;
    const submit = formElement.querySelector('[type="submit"]');
    const form = new FormData(formElement);
    const selectedBom = formElement.querySelector("#manufacturing-wo-bom").selectedOptions[0];
    const body = {
      order_number: String(form.get("order_number") || "").trim(),
      bom_id: String(form.get("bom_id") || ""),
      output_item_id: selectedBom ? selectedBom.dataset.outputItem || "" : "",
      planned_quantity: String(form.get("planned_quantity") || "").trim(),
      planned_start: String(form.get("planned_start") || "") || null,
      planned_end: String(form.get("planned_end") || "") || null
    };
    submit.disabled = true;
    try {
      const result = await procurementRequest("/manufacturing/work-orders", { method: "POST", mutate: true, body, idempotencyKey: requestKeyFor(formElement, body) });
      clearRequestKey(formElement);
      formElement.reset();
      manufacturingMessage("Work order " + result.order_number + " saved as " + result.status + ".", "success");
      await refreshManufacturing();
    } catch (error) { manufacturingMessage(error.message, "error"); }
    finally { submit.disabled = false; }
  });
  const bindManufacturingAction = (selector, attribute, buildEndpoint, successText) => {
    $(selector).addEventListener("click", async (event) => {
      const button = event.target.closest("[" + attribute + "]");
      if (!button) return;
      button.disabled = true;
      button.dataset.requestKey ||= idempotencyKey();
      try {
        const result = await procurementRequest(buildEndpoint(button.getAttribute(attribute)), { method: "POST", mutate: true, idempotencyKey: button.dataset.requestKey });
        delete button.dataset.requestKey;
        manufacturingMessage(successText + " " + (result.status || "") + ".", "success");
        await refreshManufacturing();
      } catch (error) { manufacturingMessage(error.message, "error"); button.disabled = false; }
    });
  };
  bindManufacturingAction("#manufacturing-boms", "data-activate-bom", (id) => "/manufacturing/boms/" + encodeURIComponent(id) + "/activate", "BOM activated:");
  bindManufacturingAction("#manufacturing-work-orders", "data-release-work-order", (id) => "/manufacturing/work-orders/" + encodeURIComponent(id) + "/release", "Work order released:");
  $("#treasury-add-match").addEventListener("click", () => {
    const container = $("#treasury-recon-matches");
    const first = container.querySelector("[data-recon-match]");
    if (!first) return;
    const row = first.cloneNode(true);
    const select = row.querySelector('select[name="statement_line_id"]');
    if (select) select.value = "";
    const input = row.querySelector('input[name="journal_line_id"]');
    if (input) input.value = "";
    container.appendChild(row);
    syncTreasuryReconRows();
  });
  $("#treasury-recon-matches").addEventListener("click", (event) => {
    const remove = event.target.closest("[data-remove-recon-match]");
    if (!remove) return;
    const rows = document.querySelectorAll("#treasury-recon-matches [data-recon-match]");
    if (rows.length <= 1) return;
    remove.closest("[data-recon-match]").remove();
    syncTreasuryReconRows();
    clearRequestKey($("#treasury-reconciliation-form"));
  });
  $("#treasury-account-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const formElement = event.currentTarget;
    const submit = formElement.querySelector('[type="submit"]');
    const form = new FormData(formElement);
    const body = {
      code: String(form.get("code") || "").trim(),
      name: String(form.get("name") || "").trim(),
      bank_name: String(form.get("bank_name") || "").trim(),
      account_reference: String(form.get("account_reference") || "").trim(),
      currency: String(form.get("currency") || "MMK").trim().toUpperCase()
    };
    submit.disabled = true;
    try {
      const result = await procurementRequest("/treasury/bank-accounts", { method: "POST", mutate: true, body, idempotencyKey: requestKeyFor(formElement, body) });
      clearRequestKey(formElement);
      formElement.reset();
      treasuryMessage("Bank account " + result.code + " created in " + result.currency + ".", "success");
      await refreshTreasury();
    } catch (error) { treasuryMessage(error.message, "error"); }
    finally { submit.disabled = false; }
  });
  $("#treasury-map-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const formElement = event.currentTarget;
    const submit = formElement.querySelector('[type="submit"]');
    const form = new FormData(formElement);
    const bankAccountId = String(form.get("bank_account_id") || "");
    const body = { ledger_account_id: String(form.get("ledger_account_id") || "") };
    const endpoint = "/treasury/bank-accounts/" + encodeURIComponent(bankAccountId) + "/ledger-account";
    submit.disabled = true;
    try {
      await procurementRequest(endpoint, { method: "PUT", mutate: true, body, idempotencyKey: requestKeyFor(formElement, body, "PUT " + endpoint) });
      clearRequestKey(formElement);
      formElement.reset();
      treasuryMessage("Bank account mapped to the selected ASSET ledger account.", "success");
      await refreshTreasury();
    } catch (error) { treasuryMessage(error.message, "error"); }
    finally { submit.disabled = false; }
  });
  $("#treasury-statement-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const formElement = event.currentTarget;
    const submit = formElement.querySelector('[type="submit"]');
    const form = new FormData(formElement);
    const body = {
      bank_account_id: String(form.get("bank_account_id") || ""),
      lines: [{
        external_reference: String(form.get("external_reference") || "").trim(),
        transaction_date: String(form.get("transaction_date") || ""),
        description: String(form.get("description") || "").trim() || null,
        amount: String(form.get("amount") || "").trim(),
        currency: String(form.get("currency") || "MMK").trim().toUpperCase()
      }]
    };
    submit.disabled = true;
    try {
      const result = await procurementRequest("/treasury/bank-statements/lines", { method: "POST", mutate: true, body, idempotencyKey: requestKeyFor(formElement, body) });
      clearRequestKey(formElement);
      formElement.reset();
      treasuryMessage(result.imported_count + " statement line(s) imported.", "success");
      await refreshTreasury();
    } catch (error) { treasuryMessage(error.message, "error"); }
    finally { submit.disabled = false; }
  });
  $("#treasury-reconciliation-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const formElement = event.currentTarget;
    const submit = formElement.querySelector('[type="submit"]');
    const form = new FormData(formElement);
    const matches = Array.from(formElement.querySelectorAll("[data-recon-match]")).map((row) => ({
      statement_line_id: String(row.querySelector('select[name="statement_line_id"]')?.value || ""),
      journal_line_id: String(row.querySelector('input[name="journal_line_id"]')?.value || "").trim()
    }));
    const body = {
      bank_account_id: String(form.get("bank_account_id") || ""),
      statement_start: String(form.get("statement_start") || ""),
      statement_end: String(form.get("statement_end") || ""),
      opening_balance: String(form.get("opening_balance") || "").trim(),
      closing_balance: String(form.get("closing_balance") || "").trim(),
      matches
    };
    submit.disabled = true;
    try {
      const result = await procurementRequest("/treasury/bank-reconciliations", { method: "POST", mutate: true, body, idempotencyKey: requestKeyFor(formElement, body) });
      clearRequestKey(formElement);
      formElement.reset();
      resetTreasuryReconMatches();
      treasuryMessage("Reconciliation " + String(result.id || "").slice(0, 8) + " completed with " + result.matched_line_count + " matched statement line(s).", "success");
      await refreshTreasury();
    } catch (error) { treasuryMessage(error.message, "error"); }
    finally { submit.disabled = false; }
  });
  const peopleTimestamp = (value) => {
    if (!value) return null;
    if (/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}$/.test(value)) return value + ":00Z";
    if (/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}$/.test(value)) return value + "Z";
    return value;
  };
  $("#people-employee-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const formElement = event.currentTarget;
    const submit = formElement.querySelector('[type="submit"]');
    const form = new FormData(formElement);
    const body = {
      employee_number: String(form.get("employee_number") || "").trim(),
      first_name: String(form.get("first_name") || "").trim(),
      last_name: String(form.get("last_name") || "").trim(),
      email: String(form.get("email") || "").trim() || null,
      phone: String(form.get("phone") || "").trim() || null,
      department: String(form.get("department") || "").trim() || null,
      job_title: String(form.get("job_title") || "").trim() || null,
      hire_date: String(form.get("hire_date") || "")
    };
    submit.disabled = true;
    try {
      const result = await procurementRequest("/people/employees", { method: "POST", mutate: true, body, idempotencyKey: requestKeyFor(formElement, body) });
      clearRequestKey(formElement);
      formElement.reset();
      peopleMessage("Employee " + result.employee_number + " created with status " + result.employment_status + ".", "success");
      await refreshPeople();
    } catch (error) { peopleMessage(error.message, "error"); }
    finally { submit.disabled = false; }
  });
  $("#people-attendance-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const formElement = event.currentTarget;
    const submit = formElement.querySelector('[type="submit"]');
    const form = new FormData(formElement);
    const body = {
      employee_id: String(form.get("employee_id") || ""),
      work_date: String(form.get("work_date") || ""),
      clock_in_at: peopleTimestamp(String(form.get("clock_in_at") || "")),
      clock_out_at: peopleTimestamp(String(form.get("clock_out_at") || "")),
      note: String(form.get("note") || "").trim() || null
    };
    submit.disabled = true;
    try {
      const result = await procurementRequest("/people/attendance", { method: "POST", mutate: true, body, idempotencyKey: requestKeyFor(formElement, body) });
      clearRequestKey(formElement);
      formElement.reset();
      peopleMessage("Attendance recorded for " + result.work_date + ".", "success");
      await refreshPeople();
    } catch (error) { peopleMessage(error.message, "error"); }
    finally { submit.disabled = false; }
  });
  bindMutationForm("#people-department-form", peopleMessage, "/people/departments", (form) => ({
    name: String(form.get("name") || "").trim(),
    description: optionalFormText(form, "description"),
    parent_department_id: String(form.get("parent_department_id") || "") || null
  }), refreshPeople, (result) => "Department " + result.name + " created.");
  bindMutationForm("#manufacturing-production-run-form", manufacturingMessage, "/manufacturing/production-runs", (form) => ({
    work_order_id: String(form.get("work_order_id") || ""),
    start_time: peopleTimestamp(String(form.get("start_time") || "")),
    end_time: peopleTimestamp(String(form.get("end_time") || "")),
    actual_quantity: String(form.get("actual_quantity") || "0").trim() || "0",
    scrap_quantity: String(form.get("scrap_quantity") || "0").trim() || "0",
    notes: optionalFormText(form, "notes")
  }), refreshManufacturing, (result) => "Production run " + String(result.id || "").slice(0, 8) + " recorded for " + String(result.work_order_id || "").slice(0, 8) + ".");
  bindMutationForm("#manufacturing-machine-status-form", manufacturingMessage, "/manufacturing/machine-status", (form) => ({
    machine_id: String(form.get("machine_id") || "").trim(),
    status: String(form.get("status") || "RUNNING"),
    note: optionalFormText(form, "note")
  }), refreshManufacturing, (result) => "Machine " + result.machine_id + " status recorded as " + result.status + ".");
  bindMutationForm("#crm-lead-form", customersMessage, "/crm/leads", (form) => ({
    first_name: String(form.get("first_name") || "").trim(),
    last_name: String(form.get("last_name") || "").trim(),
    email: String(form.get("email") || "").trim(),
    phone: optionalFormText(form, "phone"),
    company: optionalFormText(form, "company"),
    source: optionalFormText(form, "source")
  }), refreshCustomers, (result) => "Lead " + result.email + " created with status " + result.status + ".");
  bindMutationForm("#crm-contact-form", customersMessage, "/crm/contacts", (form) => ({
    first_name: String(form.get("first_name") || "").trim(),
    last_name: String(form.get("last_name") || "").trim(),
    email: String(form.get("email") || "").trim(),
    phone: optionalFormText(form, "phone"),
    company: optionalFormText(form, "company"),
    job_title: optionalFormText(form, "job_title")
  }), refreshCustomers, (result) => "Contact " + result.email + " created.");
  bindMutationForm("#crm-opportunity-form", customersMessage, "/crm/opportunities", (form) => ({
    name: String(form.get("name") || "").trim(),
    description: optionalFormText(form, "description"),
    estimated_value: String(form.get("estimated_value") || "").trim(),
    probability: Number.parseInt(String(form.get("probability") || "0"), 10),
    expected_close_date: String(form.get("expected_close_date") || ""),
    stage: String(form.get("stage") || "PROSPECTING")
  }), refreshCustomers, (result) => "Opportunity " + result.name + " created in stage " + result.stage + ".");
  bindMutationForm("#crm-campaign-form", customersMessage, "/crm/campaigns", (form) => ({
    name: String(form.get("name") || "").trim(),
    description: optionalFormText(form, "description"),
    start_date: String(form.get("start_date") || ""),
    end_date: String(form.get("end_date") || ""),
    budget: String(form.get("budget") || "0").trim() || "0"
  }), refreshCustomers, (result) => "Campaign " + result.name + " created with budget " + result.budget + ".");
  $("#sales-order-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const formElement = event.currentTarget, submit = formElement.querySelector('[type="submit"]'), form = new FormData(formElement);
    const body = { customer_id: String(form.get("customer_id")), order_number: String(form.get("order_number")).trim(), currency: String(form.get("currency") || "MMK").trim().toUpperCase(), notes: null, lines: [{ item_id: String(form.get("item_id")), description: String(form.get("description") || "").trim() || null, quantity: String(form.get("quantity")).trim(), unit_price: String(form.get("unit_price")).trim(), discount_amount: String(form.get("discount_amount") || "0").trim() }] };
    submit.disabled = true;
    try {
      const result = await procurementRequest("/sales/orders", { method: "POST", mutate: true, body, idempotencyKey: requestKeyFor(formElement, body) });
      clearRequestKey(formElement); formElement.reset();
      salesMessage("Draft sales order " + result.order_number + " created. Confirm it before shipping.", "success");
      await refreshSales();
    } catch (error) { salesMessage(error.message, "error"); }
    finally { submit.disabled = false; }
  });
  $("#shipment-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const formElement = event.currentTarget, submit = formElement.querySelector('[type="submit"]'), form = new FormData(formElement);
    const body = { sales_order_id: String(form.get("sales_order_id")), warehouse_id: String(form.get("warehouse_id")), shipment_number: String(form.get("shipment_number")).trim(), lines: [{ sales_order_line_id: String(form.get("sales_order_line_id")), quantity: String(form.get("quantity")).trim() }] };
    submit.disabled = true;
    try {
      const result = await procurementRequest("/fulfillment/shipments", { method: "POST", mutate: true, body, idempotencyKey: requestKeyFor(formElement, body) });
      clearRequestKey(formElement); formElement.reset();
      $("#shipment-line").innerHTML = '<option value="">Choose an order first</option>';
      salesMessage("Draft shipment " + result.shipment_number + " created. Post it to issue stock.", "success");
      await refreshSales();
    } catch (error) { salesMessage(error.message, "error"); }
    finally { submit.disabled = false; }
  });

  $("#purchase-orders").addEventListener("click", async (event) => {
    const approve = event.target.closest("[data-approve-order]");
    const receive = event.target.closest("[data-receive-order]");
    if (receive) {
      $("#receipt-order").value = receive.dataset.receiveOrder;
      await loadPurchaseOrderLines(receive.dataset.receiveOrder);
      $("#receipt-order").scrollIntoView({ behavior: "smooth", block: "center" });
    }
    if (approve) {
      approve.disabled = true;
      approve.dataset.requestKey ||= idempotencyKey();
      try {
        const result = await procurementRequest("/procurement/purchase-orders/" + encodeURIComponent(approve.dataset.approveOrder) + "/approve", { method: "POST", mutate: true, idempotencyKey: approve.dataset.requestKey });
        delete approve.dataset.requestKey;
        procurementMessage("Purchase order " + result.order_number + " approved.", "success");
        await refreshProcurement();
      } catch (error) { procurementMessage(error.message, "error"); approve.disabled = false; }
    }
  });
  $("#purchase-returns").addEventListener("click", async (event) => {
    const post = event.target.closest("[data-post-purchase-return]");
    if (!post) return;
    post.disabled = true;
    post.dataset.requestKey ||= idempotencyKey();
    try {
      await procurementRequest("/procurement/returns/" + encodeURIComponent(post.dataset.postPurchaseReturn) + "/post", { method: "POST", mutate: true, idempotencyKey: post.dataset.requestKey });
      delete post.dataset.requestKey;
      procurementMessage("Purchase return posted; source-warehouse stock issue committed.", "success");
      await refreshProcurement();
    } catch (error) { procurementMessage(error.message, "error"); post.disabled = false; }
  });
  const bindReturnDraftForm = (selector, endpoint, message) => {
    $(selector).addEventListener("submit", async (event) => {
      event.preventDefault();
      const formElement = event.currentTarget;
      const form = new FormData(formElement);
      const body = {
        source_id: String(form.get("source_id")).trim(),
        return_number: String(form.get("return_number")).trim(),
        reason: String(form.get("reason")).trim(),
        lines: [{ source_line_id: String(form.get("source_line_id")).trim(), quantity: String(form.get("quantity")).trim() }]
      };
      const submit = formElement.querySelector('[type="submit"]');
      submit.disabled = true;
      try {
        const result = await procurementRequest(endpoint, { method: "POST", mutate: true, body, idempotencyKey: requestKeyFor(formElement, body) });
        clearRequestKey(formElement);
        formElement.reset();
        message(result.return_number + " saved as DRAFT. Post it to commit the stock movement.", "success");
        if (endpoint === "/sales/returns") await refreshSales();
        else await refreshProcurement();
      } catch (error) { message(error.message, "error"); }
      finally { submit.disabled = false; }
    });
  };
  bindReturnDraftForm("#sales-return-form", "/sales/returns", salesMessage);
  bindReturnDraftForm("#purchase-return-form", "/procurement/returns", procurementMessage);
  $("#supplier-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const formElement = event.currentTarget;
    const submit = formElement.querySelector('[type="submit"]');
    const form = new FormData(formElement);
    const body = { code: String(form.get("code")).trim(), name: String(form.get("name")).trim(), email: String(form.get("email") || "").trim() || null, tax_identifier: String(form.get("tax_identifier") || "").trim() || null };
    submit.disabled = true;
    try {
      const result = await procurementRequest("/procurement/suppliers", { method: "POST", mutate: true, body, idempotencyKey: requestKeyFor(formElement, body) });
      clearRequestKey(formElement);
      formElement.reset();
      procurementMessage("Supplier " + result.code + " created.", "success");
      await refreshProcurement();
    } catch (error) { procurementMessage(error.message, "error"); }
    finally { submit.disabled = false; }
  });
  $("#purchase-order-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const formElement = event.currentTarget;
    const submit = formElement.querySelector('[type="submit"]');
    const form = new FormData(formElement);
    const body = { supplier_id: String(form.get("supplier_id")), order_number: String(form.get("order_number")).trim(), currency: String(form.get("currency")), lines: [{ item_id: String(form.get("item_id")), description: String(form.get("description") || "").trim() || null, quantity: String(form.get("quantity")).trim(), unit_price: String(form.get("unit_price")).trim() }] };
    submit.disabled = true;
    try {
      const result = await procurementRequest("/procurement/purchase-orders", { method: "POST", mutate: true, body, idempotencyKey: requestKeyFor(formElement, body) });
      clearRequestKey(formElement);
      formElement.reset();
      procurementMessage("Draft purchase order " + result.order_number + " created. Approve it before receiving goods.", "success");
      await refreshProcurement();
    } catch (error) { procurementMessage(error.message, "error"); }
    finally { submit.disabled = false; }
  });
  $("#goods-receipt-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const formElement = event.currentTarget;
    const submit = formElement.querySelector('[type="submit"]');
    const form = new FormData(formElement);
    const body = { purchase_order_id: String(form.get("purchase_order_id")), receipt_number: String(form.get("receipt_number")).trim(), lines: [{ purchase_order_line_id: String(form.get("purchase_order_line_id")), warehouse_id: String(form.get("warehouse_id")), quantity: String(form.get("quantity")).trim() }] };
    submit.disabled = true;
    try {
      const result = await procurementRequest("/procurement/goods-receipts", { method: "POST", mutate: true, body, idempotencyKey: requestKeyFor(formElement, body) });
      clearRequestKey(formElement);
      formElement.reset();
      $("#receipt-line").innerHTML = '<option value="">Choose an order first</option>';
      procurementMessage("Goods receipt " + result.receipt_number + " posted. Purchase order status: " + result.purchase_order_status + ".", "success");
      await refreshProcurement();
    } catch (error) { procurementMessage(error.message, "error"); }
    finally { submit.disabled = false; }
  });

  const financeFormValue = (form, key) => String(form.get(key) || "").trim();
  const bindFinanceDraftForm = (selector, endpoint, buildBody, successText) => {
    $(selector).addEventListener("submit", async (event) => {
      event.preventDefault();
      const formElement = event.currentTarget;
      const submit = formElement.querySelector('[type="submit"]');
      const form = new FormData(formElement);
      const body = buildBody(form);
      submit.disabled = true;
      try {
        const result = await procurementRequest(endpoint, { method: "POST", mutate: true, body, idempotencyKey: requestKeyFor(formElement, body) });
        clearRequestKey(formElement);
        formElement.reset();
        financeMessage(successText + " " + (result.invoice_number || result.receipt_number || result.payment_number || result.number || "") + " saved as DRAFT.", "success");
        await refreshFinance();
      } catch (error) { financeMessage(error.message, "error"); }
      finally { submit.disabled = false; }
    });
  };
  bindFinanceDraftForm("#finance-sales-invoice-form", "/sales/invoices", (form) => ({
    customer_id: financeFormValue(form, "customer_id"),
    sales_order_id: financeFormValue(form, "sales_order_id"),
    invoice_number: financeFormValue(form, "invoice_number"),
    currency: financeFormValue(form, "currency").toUpperCase(),
    subtotal: financeFormValue(form, "subtotal"),
    tax_amount: financeFormValue(form, "tax_amount"),
    due_date: financeFormValue(form, "due_date") || null,
    lines: [{ item_id: financeFormValue(form, "item_id"), description: null, quantity: financeFormValue(form, "quantity"), unit_price: financeFormValue(form, "unit_price") }]
  }), "Customer invoice");
  bindFinanceDraftForm("#finance-supplier-invoice-form", "/finance/supplier-invoices", (form) => ({
    supplier_id: financeFormValue(form, "supplier_id"),
    purchase_order_id: financeFormValue(form, "purchase_order_id") || null,
    invoice_number: financeFormValue(form, "invoice_number"),
    currency: financeFormValue(form, "currency").toUpperCase(),
    subtotal: financeFormValue(form, "subtotal"),
    tax_amount: financeFormValue(form, "tax_amount"),
    due_date: financeFormValue(form, "due_date") || null,
    lines: [{ item_id: financeFormValue(form, "item_id"), purchase_order_line_id: null, description: null, quantity: financeFormValue(form, "quantity"), unit_price: financeFormValue(form, "unit_price") }]
  }), "Supplier invoice");
  bindFinanceDraftForm("#finance-customer-receipt-form", "/finance/customer-receipts", (form) => ({
    customer_id: financeFormValue(form, "customer_id"),
    receipt_number: financeFormValue(form, "receipt_number"),
    currency: financeFormValue(form, "currency").toUpperCase(),
    amount: financeFormValue(form, "amount"),
    received_on: financeFormValue(form, "received_on")
  }), "Customer receipt");
  bindFinanceDraftForm("#finance-supplier-payment-form", "/finance/supplier-payments", (form) => ({
    supplier_id: financeFormValue(form, "supplier_id"),
    payment_number: financeFormValue(form, "payment_number"),
    currency: financeFormValue(form, "currency").toUpperCase(),
    amount: financeFormValue(form, "amount"),
    paid_on: financeFormValue(form, "paid_on")
  }), "Supplier payment");

  const bindFinancePostingForm = (selector, endpointFor, buildBody, successText) => {
    $(selector).addEventListener("submit", async (event) => {
      event.preventDefault();
      const formElement = event.currentTarget;
      const submit = formElement.querySelector('[type="submit"]');
      const form = new FormData(formElement);
      const body = buildBody(form);
      submit.disabled = true;
      try {
        const endpoint = endpointFor(form);
        const result = await procurementRequest(endpoint, { method: "POST", mutate: true, body, idempotencyKey: requestKeyFor(formElement, body, "POST " + endpoint) });
        clearRequestKey(formElement);
        formElement.reset();
        financeMessage(successText + " posted. Journal " + (result.journal_number || result.journal_id || "created") + ".", "success");
        await refreshFinance();
      } catch (error) { financeMessage(error.message, "error"); }
      finally { submit.disabled = false; }
    });
  };
  const financePostingValue = (form, key) => String(form.get(key) || "").trim();
  const invoicePostingBody = (form) => ({
    period_id: financePostingValue(form, "period_id"),
    effective_date: financePostingValue(form, "effective_date"),
    debit_account_id: financePostingValue(form, "debit_account_id"),
    credit_account_id: financePostingValue(form, "credit_account_id"),
    tax_account_id: financePostingValue(form, "tax_account_id") || null
  });
  bindFinancePostingForm("#finance-sales-invoice-post-form",
    (form) => "/sales/invoices/" + encodeURIComponent(financePostingValue(form, "document_id")) + "/post",
    invoicePostingBody, "Customer invoice");
  bindFinancePostingForm("#finance-supplier-invoice-post-form",
    (form) => "/finance/supplier-invoices/" + encodeURIComponent(financePostingValue(form, "document_id")) + "/post",
    invoicePostingBody, "Supplier invoice");
  const settlementBody = (form) => ({
    bank_account_id: financePostingValue(form, "bank_account_id"),
    control_account_id: financePostingValue(form, "control_account_id"),
    period_id: financePostingValue(form, "period_id"),
    allocations: [{ invoice_id: financePostingValue(form, "invoice_id"), amount: financePostingValue(form, "amount") }]
  });
  bindFinancePostingForm("#finance-customer-receipt-post-form",
    (form) => "/finance/customer-receipts/" + encodeURIComponent(financePostingValue(form, "document_id")) + "/post",
    settlementBody, "Customer receipt");
  bindFinancePostingForm("#finance-supplier-payment-post-form",
    (form) => "/finance/supplier-payments/" + encodeURIComponent(financePostingValue(form, "document_id")) + "/post",
    settlementBody, "Supplier payment");


  $("#finance-advance-request-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const formElement = event.currentTarget, form = new FormData(formElement), submit = formElement.querySelector('[type="submit"]');
    const body = { supplier_id: financeFormValue(form, "supplier_id"), advance_number: financeFormValue(form, "advance_number"), currency: financeFormValue(form, "currency").toUpperCase(), amount: financeFormValue(form, "amount") };
    submit.disabled = true;
    try {
      const result = await procurementRequest("/finance/supplier-advances", { method: "POST", mutate: true, body, idempotencyKey: requestKeyFor(formElement, body) });
      clearRequestKey(formElement); formElement.reset();
      financeMessage("Supplier advance " + result.advance_number + " requested. A different authorized user must approve it.", "success");
      await refreshFinance();
    } catch (error) { financeMessage(error.message, "error"); }
    finally { submit.disabled = false; }
  });
  $("#finance-advances").addEventListener("click", async (event) => {
    const button = event.target.closest("[data-approve-advance]");
    if (!button) return;
    button.disabled = true;
    button.dataset.requestKey ||= idempotencyKey();
    try {
      const result = await procurementRequest("/finance/supplier-advances/" + encodeURIComponent(button.dataset.approveAdvance) + "/approve", { method: "POST", mutate: true, idempotencyKey: button.dataset.requestKey });
      delete button.dataset.requestKey;
      financeMessage("Supplier advance approved: " + result.advance_number + ".", "success");
      await refreshFinance();
    } catch (error) { financeMessage(error.message, "error"); button.disabled = false; }
  });
  const bindAdvanceAction = (selector, action, buildBody, successText) => {
    $(selector).addEventListener("submit", async (event) => {
      event.preventDefault();
      const formElement = event.currentTarget, form = new FormData(formElement), submit = formElement.querySelector('[type="submit"]');
      const advanceId = financeFormValue(form, "advance_id");
      const body = buildBody(form);
      const endpoint = "/finance/supplier-advances/" + encodeURIComponent(advanceId) + "/" + action;
      submit.disabled = true;
      try {
        const result = await procurementRequest(endpoint, { method: "POST", mutate: true, body, idempotencyKey: requestKeyFor(formElement, body, endpoint) });
        clearRequestKey(formElement); formElement.reset();
        financeMessage(successText + " Journal " + (result.journal_id || "posted") + ".", "success");
        await refreshFinance();
      } catch (error) { financeMessage(error.message, "error"); }
      finally { submit.disabled = false; }
    });
  };
  bindAdvanceAction("#finance-advance-pay-form", "pay", (form) => ({
    bank_account_id: financeFormValue(form, "bank_account_id"),
    advance_account_id: financeFormValue(form, "advance_account_id"),
    period_id: financeFormValue(form, "period_id"),
    paid_on: financeFormValue(form, "paid_on")
  }), "Supplier advance payment");
  bindAdvanceAction("#finance-advance-apply-form", "apply", (form) => ({
    invoice_id: financeFormValue(form, "invoice_id"),
    amount: financeFormValue(form, "amount"),
    period_id: financeFormValue(form, "period_id"),
    applied_on: financeFormValue(form, "applied_on")
  }), "Supplier advance application");


  const bindInventoryCreateForm = (selector, endpoint, buildBody, successText) => {
    $(selector).addEventListener("submit", async (event) => {
      event.preventDefault();
      const formElement = event.currentTarget;
      const submit = formElement.querySelector('[type="submit"]');
      const form = new FormData(formElement);
      const body = buildBody(form);
      submit.disabled = true;
      try {
        const result = await procurementRequest(endpoint, { method: "POST", mutate: true, body, idempotencyKey: requestKeyFor(formElement, body) });
        clearRequestKey(formElement);
        formElement.reset();
        const label = result.sku || result.code || result.adjustment_number || result.transfer_number || "";
        inventoryMessage(successText + " " + label + ".", "success");
        await refreshInventory();
      } catch (error) { inventoryMessage(error.message, "error"); }
      finally { submit.disabled = false; }
    });
  };
  bindInventoryCreateForm("#inventory-item-form", "/inventory/items", (form) => ({
    sku: String(form.get("sku") || "").trim(),
    name: String(form.get("name") || "").trim(),
    base_uom: String(form.get("base_uom") || "").trim(),
    reorder_point: String(form.get("reorder_point") || "0").trim() || "0",
    safety_stock: String(form.get("safety_stock") || "0").trim() || "0"
  }), "Inventory item created:");
  bindInventoryCreateForm("#inventory-warehouse-form", "/inventory/warehouses", (form) => ({
    code: String(form.get("code") || "").trim(),
    name: String(form.get("name") || "").trim(),
    location: String(form.get("location") || "").trim() || null
  }), "Warehouse created:");
  bindInventoryCreateForm("#inventory-adjustment-form", "/inventory/stock/adjustments", (form) => ({
    adjustment_number: String(form.get("adjustment_number") || "").trim(),
    warehouse_id: String(form.get("warehouse_id") || ""),
    reason: String(form.get("reason") || "").trim(),
    lines: [{
      item_id: String(form.get("item_id") || ""),
      direction: String(form.get("direction") || "IN"),
      quantity: String(form.get("quantity") || "").trim(),
      unit_cost: String(form.get("unit_cost") || "").trim() || null
    }]
  }), "Stock adjustment saved as DRAFT:");
  bindInventoryCreateForm("#inventory-transfer-form", "/inventory/stock/transfers", (form) => ({
    transfer_number: String(form.get("transfer_number") || "").trim(),
    source_warehouse_id: String(form.get("source_warehouse_id") || ""),
    target_warehouse_id: String(form.get("target_warehouse_id") || ""),
    lines: [{
      item_id: String(form.get("item_id") || ""),
      quantity: String(form.get("quantity") || "").trim()
    }]
  }), "Stock transfer saved as DRAFT:");
  const bindInventoryPosting = (selector, attribute, endpointPrefix, successText) => {
    $(selector).addEventListener("click", async (event) => {
      const button = event.target.closest("[" + attribute + "]");
      if (!button) return;
      button.disabled = true;
      button.dataset.requestKey ||= idempotencyKey();
      try {
        const result = await procurementRequest(endpointPrefix + encodeURIComponent(button.getAttribute(attribute)) + "/post", { method: "POST", mutate: true, idempotencyKey: button.dataset.requestKey });
        delete button.dataset.requestKey;
        inventoryMessage(successText + " " + (result.line_count || "Stock") + " line(s) committed to the stock ledger.", "success");
        await refreshInventory();
      } catch (error) { inventoryMessage(error.message, "error"); button.disabled = false; }
    });
  };
  bindInventoryPosting("#inventory-adjustments", "data-post-adjustment", "/inventory/stock/adjustments/", "Stock adjustment posted.");
  bindInventoryPosting("#inventory-transfers", "data-post-transfer", "/inventory/stock/transfers/", "Stock transfer posted.");

  function renderAiRun(run) {
    const proposals = Array.isArray(run.proposals) ? run.proposals : [];
    const tools = Array.isArray(run.tools_used) ? run.tools_used : [];
    const answer = typeof run.answer === "string" ? run.answer : "";
    const proposalHtml = proposals.length ? proposals.map((proposal) =>
      '<article class="ai-proposal"><b>' + escapeHtml(proposal.title || proposal.operation || "Proposal") + '</b>' +
      '<p>' + escapeHtml(proposal.reason || "") + '</p><small>' + escapeHtml(proposal.operation || "") +
      ' · ' + escapeHtml(proposal.status || "PENDING_REVIEW") + ' · ' + escapeHtml(proposal.execution || "NOT_EXECUTED") + '</small>' +
      '<pre>' + escapeHtml(JSON.stringify(proposal.payload || {}, null, 2)) + '</pre></article>'
    ).join("") : '<p class="form-hint">No business proposal was produced.</p>';
    $("#ai-agent-result").innerHTML =
      '<p>' + escapeHtml(answer || (run.error_code ? "Run failed: " + run.error_code : "No answer returned.")) + '</p>' +
      '<p class="form-hint">Run ' + escapeHtml(run.id || "") + ' · ' + escapeHtml(run.provider || "") + ' / ' + escapeHtml(run.model || "") +
      (tools.length ? ' · Tools: ' + escapeHtml(tools.join(", ")) : "") + '</p>' + proposalHtml;
  }

  async function refreshAi(options = {}) {
    if (!accessToken) {
      if (!options.silent) aiAgentMessage("Connect an authorized OIDC session from Sales, Procurement or Finance first.");
      return;
    }
    const generation = sessionGeneration;
    if (!options.silent) aiAgentMessage("Loading tenant-scoped AI run history…");
    try {
      const runs = await procurementRequest("/ai/agent/runs");
      if (generation !== sessionGeneration || !accessToken) return;
      const rows = Array.isArray(runs) ? runs : [];
      $("#ai-agent-runs").innerHTML = rows.length ? rows.map((run) =>
        '<tr><td><b>' + escapeHtml(String(run.id || "").slice(0, 8)) + '</b></td><td><span class="status ' +
        (run.status === "COMPLETED" ? "paid" : run.status === "FAILED" ? "review" : "pending") + '">' +
        escapeHtml(run.status || "UNKNOWN") + '</span></td><td>' + escapeHtml((run.provider || "") + " / " + (run.model || "")) +
        '</td><td>' + escapeHtml(run.created_at || "—") + '</td><td>' +
        escapeHtml(Array.isArray(run.tools_used) ? run.tools_used.join(", ") : "") + '</td></tr>'
      ).join("") : '<tr><td colspan="5" class="empty-cell">No AI runs found.</td></tr>';
      if (!options.silent) aiAgentMessage("Loaded " + rows.length + " tenant-scoped AI run(s).", "success");
    } catch (error) {
      if (generation !== sessionGeneration || !accessToken) return;
      $("#ai-agent-runs").innerHTML = '<tr><td colspan="5" class="empty-cell">AI history unavailable for this session.</td></tr>';
      $("#ai-agent-result").textContent = "No AI run yet.";
      if (!options.silent) aiAgentMessage("AI history unavailable: " + error.message + ". The run endpoint separately requires ai.agent.read.", "error");
    }
  }

  const aiAgentMessage = (message, kind = "info") => {
    const el = $("#ai-agent-message");
    el.textContent = message;
    el.className = "procurement-message " + kind;
  };
  $("#ai-refresh").addEventListener("click", () => void refreshAi());
  $("#ai-agent-form").addEventListener("submit", async (event) => {
    event.preventDefault();
    const formElement = event.currentTarget;
    const submit = formElement.querySelector('[type="submit"]');
    const body = { prompt: String(new FormData(formElement).get("prompt") || "").trim() };
    if (!body.prompt) return;
    const generation = sessionGeneration;
    submit.disabled = true;
    aiAgentMessage("Running the configured AI provider. Read-only tool calls are permission-checked by the API…");
    try {
      const result = await procurementRequest("/ai/agent/runs", {
        method: "POST", mutate: true, body, idempotencyKey: requestKeyFor(formElement, body)
      });
      if (generation !== sessionGeneration || !accessToken) return;
      clearRequestKey(formElement);
      formElement.reset();
      renderAiRun(result);
      aiAgentMessage("AI run " + result.status + ". All proposals remain pending review and were not executed.", result.status === "COMPLETED" ? "success" : "error");
      await refreshAi({ silent: true });
    } catch (error) {
      if (generation !== sessionGeneration || !accessToken) return;
      aiAgentMessage(error.message, "error");
    } finally {
      submit.disabled = false;
    }
  });

  void loadOidcConfig();
  handleOidcCallbackOnLoad();
  checkApi();
})();