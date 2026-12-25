import init, { evaluate_formula_with_options, init_panic_hook, ReplWasmSession } from 'monist-wasm';

let initialized = false;
let replSession: ReplWasmSession | null = null;

self.onmessage = async (e: MessageEvent) => {
  const data = e.data;

  if (!initialized) {
    try {
      await init();
      init_panic_hook();
      replSession = new ReplWasmSession();
      initialized = true;
    } catch (err: unknown) {
      initialized = false;
      replSession = null;
      const msg = err instanceof Error ? err.message : String(err);
      self.postMessage({ id: data.id, success: false, error: 'Worker failed to initialize WASM: ' + msg });
      return;
    }
  }

  // Handle Stateful REPL commands
  if (data.type === 'REPL_COMMAND') {
    try {
      const line = (data.rawCmd || data.line || '').trim();
      const resp = replSession!.process_repl_line(line) as {
        success: boolean;
        output_lines?: string[];
        state?: unknown;
        error?: string | null;
      };
      let sessionJson: string | undefined;
      if (resp.success && line !== 'help') {
        try {
          sessionJson = replSession!.export_session_json();
        } catch {
          sessionJson = undefined;
        }
      }
      self.postMessage({
        id: data.id,
        type: 'REPL_UPDATE',
        success: resp.success,
        output_lines: resp.output_lines || [],
        state: resp.state,
        error: resp.error,
        sessionJson,
      });
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : String(err);
      self.postMessage({ id: data.id, success: false, type: 'REPL_ERROR', error: msg });
    }
    return;
  }

  if (data.type === 'REPL_EXPORT_SESSION') {
    try {
      const json = replSession!.export_session_json();
      self.postMessage({
        id: data.id,
        type: 'REPL_SESSION_EXPORT',
        success: true,
        json,
        download: Boolean(data.download),
      });
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : String(err);
      self.postMessage({ id: data.id, success: false, type: 'REPL_ERROR', error: msg });
    }
    return;
  }

  if (data.type === 'REPL_IMPORT_SESSION') {
    try {
      const jsonStr = typeof data.json === 'string' ? data.json : '';
      const resp = replSession!.import_session_json(jsonStr) as {
        success: boolean;
        output_lines?: string[];
        state?: unknown;
        error?: string | null;
      };
      let sessionJson: string | undefined;
      if (resp.success) {
        try {
          sessionJson = replSession!.export_session_json();
        } catch {
          sessionJson = undefined;
        }
      }
      self.postMessage({
        id: data.id,
        type: 'REPL_UPDATE',
        success: resp.success,
        output_lines: data.silent ? [] : (resp.output_lines || []),
        state: resp.state,
        error: resp.error,
        sessionJson,
      });
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : String(err);
      self.postMessage({ id: data.id, success: false, type: 'REPL_ERROR', error: msg });
    }
    return;
  }

  if (data.type === 'REPL_FOCUS_GOAL') {
    try {
      const idx = typeof data.index === 'number' ? data.index : 0;
      const resp = replSession!.focus_goal(idx) as {
        success: boolean;
        output_lines?: string[];
        state?: unknown;
        error?: string | null;
      };
      let sessionJson: string | undefined;
      if (resp.success) {
        try {
          sessionJson = replSession!.export_session_json();
        } catch {
          sessionJson = undefined;
        }
      }
      self.postMessage({
        id: data.id,
        type: 'REPL_UPDATE',
        success: resp.success,
        output_lines: resp.output_lines || [],
        state: resp.state,
        error: resp.error,
        sessionJson,
      });
    } catch (err: unknown) {
      const msg = err instanceof Error ? err.message : String(err);
      self.postMessage({ id: data.id, success: false, type: 'REPL_ERROR', error: msg });
    }
    return;
  }

  if (data.type === 'REPL_RESET') {
    replSession = new ReplWasmSession();
    self.postMessage({
      id: data.id,
      type: 'REPL_UPDATE',
      success: true,
      output_lines: ['REPL session reset.'],
      state: null,
    });
    return;
  }

  // Handle Stateless Bounds Checker with live engine options
  const {
    id,
    query,
    enableClosedConstants = true,
    enableCounting = false,
    traceTopology = false,
    stcanDomains = 'N',
  } = data;

  try {
    const res = evaluate_formula_with_options(
      query,
      Boolean(enableClosedConstants),
      Boolean(enableCounting),
      Boolean(traceTopology),
      typeof stcanDomains === 'string' ? stcanDomains : 'N'
    );
    self.postMessage({
      id,
      success: true,
      data: res,
    });
  } catch (err: unknown) {
    const msg = err instanceof Error ? err.message : String(err);
    self.postMessage({
      id,
      success: false,
      error: msg,
    });
  }
};
