/* Noir web panel: zero-dependency frontend for the store, hosting panel, and account. */
(() => {
  'use strict';

  const state = {
    products: [],
    catalogError: '',
    me: null,
    servers: [],
    linkCode: '',
    busyProduct: null,
    authMode: 'login',
  };

  const ICONS = {
    bolt: '<svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M13 2 4 14h7l-1 8 9-12h-7l1-8Z"/></svg>',
    lock: '<svg width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><rect x="4" y="10" width="16" height="11" rx="3"/><path d="M8 10V7a4 4 0 0 1 8 0v3"/><circle cx="12" cy="15.5" r="1.2" fill="currentColor"/></svg>',
    key: '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="8" cy="15" r="4"/><path d="m11 12 8-8 2 2-2 2 2 2-3 3-2-2-3 3"/></svg>',
    link: '<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10 13a5 5 0 0 0 7.5.5l2-2a5 5 0 0 0-7-7l-1.2 1.2"/><path d="M14 11a5 5 0 0 0-7.5-.5l-2 2a5 5 0 0 0 7 7l1.2-1.2"/></svg>',
    copy: '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5 15V6a2 2 0 0 1 2-2h9"/></svg>',
    play: '<svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor"><path d="M7 4.5v15l13-7.5-13-7.5Z"/></svg>',
    stop: '<svg width="14" height="14" viewBox="0 0 24 24" fill="currentColor"><rect x="6" y="6" width="12" height="12" rx="2"/></svg>',
    trash: '<svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v5M14 11v5"/></svg>',
  };

  function byId(id) {
    return document.getElementById(id);
  }

  function icon(name) {
    const span = document.createElement('span');
    span.className = 'icon';
    span.setAttribute('aria-hidden', 'true');
    span.innerHTML = ICONS[name] || '';
    return span;
  }

  function appendChildren(parent, children) {
    for (const child of children.flat(Infinity)) {
      if (child === null || child === undefined || child === false) {
        continue;
      }
      parent.append(child instanceof Node ? child : document.createTextNode(String(child)));
    }
  }

  /** Tiny DOM builder. Strings always become text nodes, never HTML. */
  function h(tag, props = {}, ...children) {
    const node = document.createElement(tag);
    for (const [key, value] of Object.entries(props || {})) {
      if (value === undefined || value === null || value === false) {
        continue;
      }
      if (key === 'class') {
        node.className = value;
      } else if (key === 'text') {
        node.textContent = value;
      } else if (key === 'style') {
        for (const [property, propertyValue] of Object.entries(value)) {
          if (property.startsWith('--')) {
            node.style.setProperty(property, String(propertyValue));
          } else {
            node.style[property] = propertyValue;
          }
        }
      } else if (key.startsWith('on') && typeof value === 'function') {
        node.addEventListener(key.slice(2).toLowerCase(), value);
      } else if (key === 'value') {
        node.value = value;
      } else if (key === 'checked' || key === 'disabled' || key === 'selected' || key === 'required') {
        node[key] = Boolean(value);
      } else {
        node.setAttribute(key, value === true ? '' : String(value));
      }
    }
    appendChildren(node, children);
    return node;
  }

  let toastTimer = 0;
  function toast(message, kind = 'info') {
    const node = byId('toast');
    if (!node) {
      return;
    }
    node.textContent = message;
    node.className = `toast show ${kind}`;
    window.clearTimeout(toastTimer);
    toastTimer = window.setTimeout(() => {
      node.className = 'toast';
    }, 4600);
  }

  async function api(route, options = {}) {
    const init = {
      method: options.method || 'GET',
      credentials: 'same-origin',
      headers: {},
    };
    if (options.body !== undefined) {
      init.headers['Content-Type'] = 'application/json';
      init.body = JSON.stringify(options.body);
    }
    const response = await fetch(route, init);
    const text = await response.text();
    let data = null;
    if (text) {
      try {
        data = JSON.parse(text);
      } catch {
        data = null;
      }
    }
    if (!response.ok) {
      const error = new Error((data && data.message) || `Request failed (${response.status}).`);
      error.code = data && data.error;
      error.status = response.status;
      throw error;
    }
    return data;
  }

  function formatPrice(cents, currency = 'USD') {
    try {
      return new Intl.NumberFormat('en-US', { style: 'currency', currency }).format(Number(cents) / 100);
    } catch {
      return `$${(Number(cents) / 100).toFixed(2)}`;
    }
  }

  function formatDate(iso) {
    const date = new Date(iso);
    if (Number.isNaN(date.getTime())) {
      return '—';
    }
    return date.toLocaleDateString('en-US', { month: 'short', day: 'numeric', year: 'numeric' });
  }

  function scrollToAccount() {
    const section = byId('account');
    if (section) {
      section.scrollIntoView({ behavior: 'smooth', block: 'start' });
    }
  }

  function hexToRgba(hex, alpha) {
    const value = String(hex || '').replace('#', '');
    if (!/^[0-9a-fA-F]{6}$/.test(value)) {
      return `rgba(255,255,255,${alpha})`;
    }
    const number = Number.parseInt(value, 16);
    return `rgba(${(number >> 16) & 255}, ${(number >> 8) & 255}, ${number & 255}, ${alpha})`;
  }

  // -------------------------------------------------------------------------
  // state loading
  // -------------------------------------------------------------------------

  async function loadCatalog() {
    try {
      const data = await api('/api/store/catalog');
      state.products = data.products || [];
      state.catalogError = '';
    } catch (error) {
      state.catalogError = error.message || 'The store could not be loaded.';
    }
  }

  async function loadMe() {
    try {
      state.me = await api('/api/auth/me');
    } catch (error) {
      if (error.status === 401) {
        state.me = null;
      } else {
        toast(error.message || 'Could not load your account.', 'error');
      }
    }
  }

  async function loadServers() {
    if (!state.me) {
      state.servers = [];
      return;
    }
    try {
      const data = await api('/api/servers');
      state.servers = data.servers || [];
    } catch (error) {
      if (error.status === 401) {
        state.me = null;
        state.servers = [];
      } else {
        toast(error.message || 'Could not load your servers.', 'error');
      }
    }
    scheduleServerPoll();
  }

  let pollTimer = 0;
  function scheduleServerPoll() {
    window.clearTimeout(pollTimer);
    if (!state.me) {
      return;
    }
    const pending = state.servers.some((server) => server.status === 'starting' || server.status === 'stopping');
    if (!pending) {
      return;
    }
    pollTimer = window.setTimeout(async () => {
      if (!state.me) {
        return;
      }
      const before = new Map(state.servers.map((server) => [server.id, server.status]));
      try {
        const data = await api('/api/servers');
        state.servers = data.servers || [];
      } catch {
        scheduleServerPoll();
        return;
      }
      for (const server of state.servers) {
        const previous = before.get(server.id);
        if (previous === 'starting' && server.status === 'running') {
          toast(`${server.name} is online at ${server.address}.`, 'success');
        }
        if (previous === 'starting' && (server.status === 'crashed' || server.status === 'error')) {
          toast(`${server.name} did not start. Check the server files and host Java.`, 'error');
        }
      }
      renderServers();
      scheduleServerPoll();
    }, 2000);
  }

  // -------------------------------------------------------------------------
  // rendered sections
  // -------------------------------------------------------------------------

  function renderNav() {
    const container = byId('nav-actions');
    if (!container) {
      return;
    }
    if (state.me) {
      const user = state.me.user;
      container.replaceChildren(
        h(
          'a',
          { class: 'btn btn-small btn-ghost nav-user', href: '#account' },
          h('span', { class: 'avatar avatar-small', 'aria-hidden': 'true', text: String(user.name || '?').slice(0, 1).toUpperCase() }),
          h('span', { text: user.name }),
        ),
      );
    } else {
      container.replaceChildren(h('a', { class: 'btn btn-small btn-ghost', href: '#account' }, 'Sign in'));
    }
  }

  function makePreview(product) {
    const preview = h('div', {
      class: `cosmetic-preview style-${product.style || 'halo'}`,
      style: {
        '--c1': product.primary || '#FFD166',
        '--c2': product.secondary || '#FFF4C2',
      },
      'aria-hidden': 'true',
    });
    preview.append(
      h('span', { class: 'shape' }),
      h('span', { class: 'spark s1' }),
      h('span', { class: 'spark s2' }),
      h('span', { class: 'spark s3' }),
    );
    return preview;
  }

  function productCard(product) {
    const owned = Boolean(state.me && state.me.owned && state.me.owned.some((item) => item.id === product.id));
    const equipped = Boolean(state.me && state.me.equipped && state.me.equipped.id === product.id);
    const busy = state.busyProduct === product.id;

    let label = `Buy · ${formatPrice(product.price_cents, product.currency)}`;
    if (equipped) {
      label = 'Equipped';
    } else if (owned) {
      label = 'Equip';
    } else if (busy) {
      label = 'Working…';
    }

    const button = h(
      'button',
      {
        class: `btn ${equipped ? 'btn-muted' : owned ? 'btn-secondary' : 'btn-primary'}`,
        type: 'button',
        disabled: equipped || busy,
        onclick: () => (owned ? toggleEquip(product.id) : buyProduct(product)),
      },
      label,
    );

    return h(
      'article',
      { class: `product-card${equipped ? ' is-equipped' : ''}` },
      makePreview(product),
      h(
        'div',
        { class: 'product-body' },
        h(
          'div',
          { class: 'product-title-row' },
          h('h3', { text: product.name }),
          owned ? h('span', { class: 'tag', text: equipped ? 'Equipped' : 'Owned' }) : null,
        ),
        h('p', { text: product.description }),
        h('div', { class: 'product-foot' }, h('span', { class: 'price', text: formatPrice(product.price_cents, product.currency) }), button),
      ),
    );
  }

  function renderStore() {
    const grid = byId('store-grid');
    if (!grid) {
      return;
    }
    if (state.catalogError) {
      grid.replaceChildren(
        h('div', { class: 'empty-state', style: { gridColumn: '1 / -1' } }, h('strong', { text: 'The store is unavailable.' }), state.catalogError),
      );
      grid.setAttribute('aria-busy', 'false');
      return;
    }
    if (state.products.length === 0) {
      grid.replaceChildren(
        h('div', { class: 'skeleton-card' }),
        h('div', { class: 'skeleton-card' }),
        h('div', { class: 'skeleton-card' }),
        h('div', { class: 'skeleton-card' }),
      );
      grid.setAttribute('aria-busy', 'true');
      return;
    }
    grid.replaceChildren(...state.products.map(productCard));
    grid.setAttribute('aria-busy', 'false');
  }

  async function buyProduct(product) {
    if (state.busyProduct) {
      return;
    }
    if (!state.me) {
      toast(`Sign in to buy ${product.name}.`, 'info');
      scrollToAccount();
      return;
    }
    state.busyProduct = product.id;
    renderStore();
    try {
      const result = await api('/api/store/checkout', {
        method: 'POST',
        body: { product_id: product.id },
      });
      if (result.demo) {
        toast(`Demo order complete for ${product.name}. No money was charged.`, 'success');
        await loadMe();
        state.busyProduct = null;
        renderAll();
        scrollToAccount();
      } else {
        window.location.assign(result.checkout_url);
      }
    } catch (error) {
      state.busyProduct = null;
      renderAll();
      toast(error.message || 'Checkout failed.', 'error');
    }
  }

  async function toggleEquip(productId) {
    if (state.busyProduct) {
      return;
    }
    state.busyProduct = productId || 'none';
    renderStore();
    renderAccount();
    try {
      const data = await api('/api/cosmetics/equip', {
        method: 'POST',
        body: { product_id: productId },
      });
      state.me = data;
      if (productId) {
        const name = data.equipped ? data.equipped.name : 'Cosmetic';
        toast(`Equipped ${name}. Run "noir cosmetics" before your next launch.`, 'success');
      } else {
        toast('Cosmetic unequipped. Run "noir cosmetics" to refresh the game.', 'success');
      }
    } catch (error) {
      toast(error.message || 'Could not update the equipped cosmetic.', 'error');
    } finally {
      state.busyProduct = null;
      renderAll();
    }
  }

  const STATUS_LABELS = {
    stopped: 'Stopped',
    starting: 'Starting',
    running: 'Online',
    stopping: 'Stopping',
    crashed: 'Crashed',
    error: 'Error',
  };

  async function copyAddress(address) {
    try {
      await navigator.clipboard.writeText(address);
      toast('Server address copied.', 'success');
    } catch {
      toast(`Server address: ${address}`, 'info');
    }
  }

  async function startServer(id) {
    try {
      toast('Starting server. The first start downloads the Minecraft server jar.', 'info');
      await api(`/api/servers/${encodeURIComponent(id)}/start`, { method: 'POST' });
      await loadServers();
      renderServers();
    } catch (error) {
      toast(error.message || 'Could not start the server.', 'error');
    }
  }

  async function stopServer(id) {
    try {
      toast('Stopping server…', 'info');
      await api(`/api/servers/${encodeURIComponent(id)}/stop`, { method: 'POST' });
      await loadServers();
      renderServers();
      toast('Server stopped.', 'success');
    } catch (error) {
      toast(error.message || 'Could not stop the server.', 'error');
    }
  }

  async function deleteServer(server) {
    const confirmed = window.confirm(`Delete "${server.name}" and its world files? This cannot be undone.`);
    if (!confirmed) {
      return;
    }
    try {
      await api(`/api/servers/${encodeURIComponent(server.id)}`, { method: 'DELETE' });
      toast('Server deleted.', 'success');
      await loadServers();
      renderServers();
    } catch (error) {
      toast(error.message || 'Could not delete the server.', 'error');
    }
  }

  function serverCard(server) {
    const active = ['starting', 'running', 'stopping'].includes(server.status);
    const canStart = ['stopped', 'crashed', 'error'].includes(server.status);
    const actions = [];

    if (canStart) {
      actions.push(
        h('button', { class: 'btn btn-small btn-primary', type: 'button', onclick: () => startServer(server.id) }, icon('play'), 'Start'),
      );
    }
    if (server.status === 'starting' || server.status === 'running') {
      actions.push(
        h('button', { class: 'btn btn-small btn-secondary', type: 'button', onclick: () => stopServer(server.id) }, icon('stop'), 'Stop'),
      );
    }
    actions.push(
      h(
        'button',
        {
          class: 'btn btn-small btn-danger',
          type: 'button',
          disabled: active,
          title: active ? 'Stop the server before deleting it' : '',
          onclick: () => deleteServer(server),
        },
        icon('trash'),
        'Delete',
      ),
    );

    return h(
      'article',
      { class: 'server-card' },
      h(
        'div',
        { class: 'server-main' },
        h(
          'div',
          { class: 'server-head' },
          h('h4', { text: server.name }),
          h('span', { class: `status status-${server.status}`, text: STATUS_LABELS[server.status] || server.status }),
        ),
        h('p', { class: 'server-motd', text: server.motd }),
        h(
          'dl',
          { class: 'server-meta' },
          h('div', {}, h('dt', { text: 'Version' }), h('dd', { text: server.version })),
          h('div', {}, h('dt', { text: 'Memory' }), h('dd', { text: `${server.memory_mb} MB` })),
          h('div', {}, h('dt', { text: 'Slots' }), h('dd', { text: String(server.max_players) })),
          h('div', {}, h('dt', { text: 'Port' }), h('dd', { text: String(server.port) })),
        ),
      ),
      h(
        'div',
        { class: 'server-address' },
        h('code', { text: server.address }),
        h('button', { class: 'btn btn-small btn-ghost', type: 'button', onclick: () => copyAddress(server.address) }, icon('copy'), 'Copy'),
      ),
      h('div', { class: 'server-actions' }, actions),
    );
  }

  function buildServerForm() {
    const nameInput = h('input', {
      id: 'server-name',
      name: 'name',
      type: 'text',
      maxlength: '32',
      placeholder: 'My Noir Realm',
      autocomplete: 'off',
      required: true,
    });
    const memorySelect = h(
      'select',
      { id: 'server-memory', name: 'memory_mb' },
      h('option', { value: '1024', text: '1 GB — small groups' }),
      h('option', { value: '2048', selected: true, text: '2 GB — recommended' }),
      h('option', { value: '4096', text: '4 GB — bigger worlds' }),
    );
    const slotsInput = h('input', {
      id: 'server-slots',
      name: 'max_players',
      type: 'number',
      min: '1',
      max: '100',
      value: '20',
      required: true,
    });
    const motdInput = h('input', {
      id: 'server-motd',
      name: 'motd',
      type: 'text',
      maxlength: '59',
      value: 'A Noir server',
      autocomplete: 'off',
    });
    const eulaInput = h('input', { id: 'server-eula', type: 'checkbox' });
    const submit = h('button', { class: 'btn btn-primary btn-block', type: 'submit' }, 'Create server');

    const form = h(
      'form',
      {
        class: 'server-form',
        onsubmit: async (event) => {
          event.preventDefault();
          if (!eulaInput.checked) {
            toast('Agree to the Minecraft EULA before creating a server.', 'error');
            return;
          }
          submit.disabled = true;
          submit.textContent = 'Creating…';
          try {
            await api('/api/servers', {
              method: 'POST',
              body: {
                name: nameInput.value.trim(),
                memory_mb: Number(memorySelect.value),
                max_players: Number(slotsInput.value),
                motd: motdInput.value.trim(),
                accept_eula: true,
              },
            });
            toast('Server created. Press Start when you are ready.', 'success');
            await loadServers();
            renderServers();
          } catch (error) {
            toast(error.message || 'Could not create the server.', 'error');
            submit.disabled = false;
            submit.textContent = 'Create server';
          }
        },
      },
      h('h3', { text: 'New server' }),
      h('p', { class: 'panel-desc', text: 'A vanilla Minecraft Java server, managed from this panel. It runs on the machine that hosts this web service.' }),
      h(
        'div',
        { class: 'form-grid' },
        h('label', { class: 'field', for: 'server-name' }, h('span', { text: 'Server name' }), nameInput),
        h(
          'div',
          { class: 'field-row' },
          h('label', { class: 'field', for: 'server-memory' }, h('span', { text: 'Memory' }), memorySelect),
          h('label', { class: 'field', for: 'server-slots' }, h('span', { text: 'Max players' }), slotsInput),
        ),
        h('label', { class: 'field', for: 'server-motd' }, h('span', { text: 'MOTD' }), motdInput),
        h('div', { class: 'field' }, h('span', { text: 'Version' }), h('span', { class: 'static-value', text: '1.21.4 Java Edition' })),
        h(
          'label',
          { class: 'check', for: 'server-eula' },
          eulaInput,
          h(
            'span',
            {},
            'I agree to the ',
            h('a', { href: 'https://aka.ms/MinecraftEULA', target: '_blank', rel: 'noopener noreferrer' }, 'Minecraft EULA'),
            '. I understand that this server runs on the Noir host and needs Java 21+.',
          ),
        ),
        h('p', { class: 'form-hint', text: 'Players must own a genuine copy of Minecraft Java Edition. The port must be reachable from the internet for friends to join.' }),
        submit,
      ),
    );
    return h('aside', { class: 'panel server-form-panel' }, form);
  }

  function renderServers() {
    const root = byId('servers-area');
    if (!root) {
      return;
    }

    if (!state.me) {
      root.replaceChildren(
        h(
          'div',
          { class: 'locked-panel' },
          h('span', { class: 'lock-badge', 'aria-hidden': 'true' }, icon('lock')),
          h('h3', { text: 'Sign in to host a server' }),
          h('p', { text: 'Server hosting is tied to your Noir account so only you can start, stop, and delete your worlds.' }),
          h('button', { class: 'btn btn-primary', type: 'button', onclick: scrollToAccount }, 'Sign in to continue'),
        ),
      );
      return;
    }

    const limit = 2;
    const list = state.servers.length
      ? h('div', { class: 'server-list' }, state.servers.map(serverCard))
      : h(
          'div',
          { class: 'empty-state' },
          h('strong', { text: 'No servers yet.' }),
          'Create one on the left. You can host up to two at a time.',
        );

    root.replaceChildren(
      h(
        'div',
        { class: 'server-layout' },
        buildServerForm(),
        h(
          'div',
          {},
          h(
            'div',
            { class: 'server-list-head' },
            h('h3', { text: 'Your servers' }),
            h('span', { class: 'count-pill', text: `${state.servers.length} / ${limit}` }),
          ),
          list,
        ),
      ),
    );
  }

  function renderAuth() {
    const root = byId('account-area');
    if (!root) {
      return;
    }
    const isRegister = state.authMode === 'register';

    const nameInput = h('input', {
      id: 'auth-name',
      name: 'name',
      type: 'text',
      maxlength: '32',
      autocomplete: 'nickname',
      placeholder: 'How players see you',
      required: true,
    });
    const emailInput = h('input', {
      id: 'auth-email',
      name: 'email',
      type: 'email',
      autocomplete: 'email',
      placeholder: 'you@example.com',
      required: true,
    });
    const passwordInput = h('input', {
      id: 'auth-password',
      name: 'password',
      type: 'password',
      minlength: '8',
      autocomplete: isRegister ? 'new-password' : 'current-password',
      placeholder: isRegister ? 'At least 8 characters' : 'Your password',
      required: true,
    });
    const submit = h('button', { class: 'btn btn-primary btn-block', type: 'submit' }, isRegister ? 'Create account' : 'Sign in');

    const form = h(
      'form',
      {
        class: 'auth-form',
        onsubmit: async (event) => {
          event.preventDefault();
          submit.disabled = true;
          const originalLabel = submit.textContent;
          submit.textContent = isRegister ? 'Creating…' : 'Signing in…';
          try {
            const data = await api(isRegister ? '/api/auth/register' : '/api/auth/login', {
              method: 'POST',
              body: {
                name: nameInput.value.trim(),
                email: emailInput.value.trim(),
                password: passwordInput.value,
              },
            });
            state.me = data;
            await loadServers();
            renderAll();
            toast(isRegister ? `Welcome to Noir, ${data.user.name}.` : `Welcome back, ${data.user.name}.`, 'success');
            if (state.linkCode) {
              window.setTimeout(() => {
                byId('account')?.scrollIntoView({ behavior: 'smooth', block: 'start' });
                byId('link-code')?.focus();
              }, 80);
            }
          } catch (error) {
            submit.disabled = false;
            submit.textContent = originalLabel;
            toast(error.message || 'Something went wrong.', 'error');
          }
        },
      },
      isRegister
        ? h('label', { class: 'field', for: 'auth-name' }, h('span', { text: 'Display name' }), nameInput)
        : null,
      h('label', { class: 'field', for: 'auth-email' }, h('span', { text: 'Email' }), emailInput),
      h('label', { class: 'field', for: 'auth-password' }, h('span', { text: 'Password' }), passwordInput),
      submit,
    );

    const side = h(
      'aside',
      { class: 'panel auth-side' },
      h(
        'div',
        {},
        h('p', { class: 'kicker' }, 'Launcher link'),
        h('h3', { text: 'Link this PC in seconds.' }),
        h(
          'p',
          { text: 'Run noir login in your terminal. This page opens with your 8-character code, and you approve it here. The launcher gets its own token; your password never touches the game.' },
        ),
        state.linkCode ? h('div', { class: 'link-code-banner' }, icon('key'), state.linkCode) : null,
      ),
      h(
        'ol',
        { class: 'steps' },
        h('li', {}, h('span', {}, isRegister ? 'Create your account' : 'Sign in to your account', ' on this page.')),
        h('li', {}, h('span', {}, 'Run ', h('code', { class: 'inline-code', text: 'noir login' }), ' on your PC.')),
        h('li', {}, h('span', {}, 'Enter the code from the launcher on this page while signed in.')),
        h('li', {}, h('span', {}, 'Run ', h('code', { class: 'inline-code', text: 'noir play' }), '.')),
      ),
    );

    root.replaceChildren(
      h(
        'div',
        { class: 'auth-layout' },
        h(
          'section',
          { class: 'panel auth-panel' },
          h(
            'div',
            { class: 'auth-tabs', role: 'tablist', 'aria-label': 'Account access' },
            h('button', { class: `auth-tab${!isRegister ? ' active' : ''}`, type: 'button', role: 'tab', 'aria-selected': String(!isRegister), onclick: () => { state.authMode = 'login'; renderAccount(); } }, 'Sign in'),
            h('button', { class: `auth-tab${isRegister ? ' active' : ''}`, type: 'button', role: 'tab', 'aria-selected': String(isRegister), onclick: () => { state.authMode = 'register'; renderAccount(); } }, 'Create account'),
          ),
          h('h3', { text: isRegister ? 'Create your account.' : 'Welcome back.' }),
          h('p', { class: 'panel-desc', text: isRegister ? 'Buy cosmetics, link the launcher, and host a world from one place.' : 'Sign in to equip cosmetics, link your launcher, and manage servers.' }),
          form,
        ),
        side,
      ),
    );
  }

  function renderSignedIn() {
    const root = byId('account-area');
    if (!root) {
      return;
    }
    const { user, owned = [], equipped = null, orders = [] } = state.me;

    const linkInput = h('input', {
      id: 'link-code',
      type: 'text',
      maxlength: '9',
      placeholder: 'ABCD-EFGH',
      autocomplete: 'off',
      spellcheck: 'false',
      'aria-label': 'Launcher link code',
      value: state.linkCode || '',
    });
    const linkForm = h(
      'form',
      {
        class: 'link-form',
        onsubmit: async (event) => {
          event.preventDefault();
          const code = linkInput.value.trim();
          if (!code) {
            toast('Enter the code shown by noir login.', 'error');
            linkInput.focus();
            return;
          }
          try {
            await api('/api/auth/device/approve', { method: 'POST', body: { user_code: code } });
            state.linkCode = '';
            linkInput.value = '';
            toast('Launcher linked. It will finish sign-in on its own.', 'success');
          } catch (error) {
            toast(error.message || 'Could not link the launcher.', 'error');
          }
        },
      },
      linkInput,
      h('button', { class: 'btn btn-primary', type: 'submit' }, icon('link'), 'Link this PC'),
    );

    const collection = owned.length
      ? h(
          'div',
          { class: 'collection' },
          owned.map((item) => {
            const isEquipped = Boolean(equipped && equipped.id === item.id);
            return h(
              'div',
              { class: 'collection-item' },
              h('span', { class: 'swatch', style: { '--c1': item.primary || '#FFD166', '--c2': item.secondary || '#FFF4C2' }, 'aria-hidden': 'true' }),
              h('div', { class: 'collection-info' }, h('strong', { text: item.name }), h('span', { text: `${item.style || 'cosmetic'} · ${isEquipped ? 'equipped' : 'owned'}` })),
              h(
                'button',
                {
                  class: `btn btn-small ${isEquipped ? 'btn-muted' : 'btn-secondary'}`,
                  type: 'button',
                  disabled: state.busyProduct !== null,
                  onclick: () => toggleEquip(isEquipped ? null : item.id),
                },
                isEquipped ? 'Unequip' : 'Equip',
              ),
            );
          }),
        )
      : h(
          'div',
          { class: 'empty-state' },
          h('strong', { text: 'Your collection is empty.' }),
          'Buy a cosmetic in the store above, then equip it here. ',
          h('a', { href: '#store', style: { color: 'var(--gold-bright)', textDecoration: 'underline' } }, 'Browse the store'),
        );

    const ordersBlock = orders.length
      ? h(
          'div',
          { class: 'orders-table-wrap' },
          h(
            'table',
            { class: 'orders-table' },
            h('thead', {}, h('tr', {}, h('th', { text: 'Item' }), h('th', { text: 'Date' }), h('th', { text: 'Amount' }), h('th', { text: 'Status' }))),
            h(
              'tbody',
              {},
              orders.map((order) =>
                h(
                  'tr',
                  {},
                  h('td', { text: order.product_name || order.product_id }),
                  h('td', { text: formatDate(order.created_at) }),
                  h('td', { text: formatPrice(order.amount_cents, order.currency) }),
                  h('td', {}, h('span', { class: `order-status ${order.status}`, text: order.status })),
                ),
              ),
            ),
          ),
        )
      : h('div', { class: 'empty-state' }, h('strong', { text: 'No orders yet.' }), 'Your purchases and their status will appear here.');

    const shell = h(
      'div',
      { class: 'account-shell' },
      h(
        'div',
        { class: 'panel signed-in-bar' },
        h(
          'div',
          { class: 'identity' },
          h('span', { class: 'avatar', 'aria-hidden': 'true', text: String(user.name || '?').slice(0, 1).toUpperCase() }),
          h('div', {}, h('strong', { text: user.name }), h('span', { text: user.email })),
        ),
        h('button', { class: 'btn btn-small btn-ghost', type: 'button', onclick: logout }, 'Sign out'),
      ),
      h(
        'div',
        { class: 'account-grid' },
        h(
          'section',
          { class: 'panel panel-pad' },
          h('h3', { text: 'Link the launcher' }),
          h('p', { class: 'panel-desc', text: 'Run noir login on your PC. Paste the code it shows below, or open the page it gives you. No password is entered in the launcher.' }),
          linkForm,
          h(
            'ol',
            { class: 'steps' },
            h('li', {}, h('span', {}, 'Run ', h('code', { class: 'inline-code', text: 'noir login' }), '.')),
            h('li', {}, h('span', {}, 'Enter the 8-character code from the terminal in the field above.')),
            h('li', {}, h('span', {}, 'The launcher saves its own token and exits the wait automatically.')),
            h('li', {}, h('span', {}, 'Run ', h('code', { class: 'inline-code', text: 'noir cosmetics' }), ' to sync your equipped look.')),
          ),
        ),
        h(
          'section',
          { class: 'panel panel-pad' },
          h('h3', { text: 'Your collection' }),
          h('p', { class: 'panel-desc', text: 'Equip one cosmetic at a time. The launcher writes it to the mod before the game starts.' }),
          collection,
        ),
      ),
      h(
        'section',
        { class: 'panel panel-pad' },
        h('h3', { text: 'Order history' }),
        h('p', { class: 'panel-desc', text: 'Demo orders are marked paid without a real charge. Stripe orders are fulfilled by a signed webhook.' }),
        ordersBlock,
      ),
    );

    root.replaceChildren(shell);
  }

  function renderAccount() {
    if (state.me) {
      renderSignedIn();
    } else {
      renderAuth();
    }
  }

  function renderAll() {
    renderNav();
    renderStore();
    renderServers();
    renderAccount();
  }

  async function logout() {
    try {
      await api('/api/auth/logout', { method: 'POST' });
    } catch {
      // The local state is cleared even if the network request fails.
    }
    window.clearTimeout(pollTimer);
    state.me = null;
    state.servers = [];
    state.busyProduct = null;
    renderAll();
    toast('Signed out.', 'info');
  }

  async function boot() {
    const presetIcon = byId('preset-icon');
    if (presetIcon) {
      presetIcon.append(icon('bolt'));
    }

    const header = byId('site-header');
    const onScroll = () => header?.classList.toggle('scrolled', window.scrollY > 12);
    window.addEventListener('scroll', onScroll, { passive: true });
    onScroll();

    const params = new URLSearchParams(window.location.search);
    state.linkCode = (params.get('link') || params.get('code') || '').trim().toUpperCase();
    const checkout = params.get('checkout');

    renderStore();
    await Promise.all([loadCatalog(), loadMe()]);
    await loadServers();
    renderAll();

    if (checkout === 'success') {
      toast(
        params.get('demo') === '1'
          ? 'Demo order complete. No money was charged — your cosmetic is ready to equip.'
          : 'Payment complete. Your cosmetic is ready to equip.',
        'success',
      );
    } else if (checkout === 'cancel') {
      toast('Checkout canceled. No charge was made.', 'info');
    }
    if (params.has('checkout') || params.has('order')) {
      params.delete('checkout');
      params.delete('order');
      params.delete('demo');
      const query = params.toString();
      window.history.replaceState(null, '', `${window.location.pathname}${query ? `?${query}` : ''}${window.location.hash || '#store'}`);
    }

    if (state.linkCode) {
      window.setTimeout(() => {
        byId('account')?.scrollIntoView({ behavior: 'smooth', block: 'start' });
        byId('link-code')?.focus();
      }, 120);
    }
  }

  void boot();
})();
