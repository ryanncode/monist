import React, { useState, useEffect, useRef, useCallback } from 'react';
import EvaluationWorker from './worker?worker';
import { SyntaxToolkit } from './SyntaxToolkit';
import './ReplConsole.css';

interface ReplConsoleProps {
  workerRef: React.MutableRefObject<Worker | null>;
  onCommandExecuted?: (cmd: string) => void;
}

interface FormattedHypothesis {
  name: string;
  formula: string;
  raw_node: number;
}

interface FormattedGoal {
  ctx: FormattedHypothesis[];
  target: string;
  raw_target_node: number;
}

interface FormattedProofState {
  goals: FormattedGoal[];
  is_stratified: boolean;
  mcm: number;
}

const STARTER_PROOFS = [
  { name: 'Modus Ponens', cmd: 'theorem ModusPonens ((x in A -> x in B) /\\ x in A) -> x in B' },
  { name: 'Identity', cmd: 'theorem Identity (x = y) -> (x = y)' },
  { name: 'De Morgan (LR)', cmd: 'theorem DeMorganLR ~(x = y \\/ y = z) -> (~(x = y) /\\ ~(y = z))' },
  { name: 'Universal Set (V ∈ V)', cmd: 'theorem UniversalBedrock V in V' },
  { name: 'Quine Atom (SC)', cmd: 'theorem QuineAtom Omega in Omega' },
  { name: 'Russell Collision', cmd: 'theorem Russell {x | ~(x in x)} in {x | ~(x in x)}' },
  { name: 'Subset Transitivity', cmd: 'theorem SubsetTrans forall A B C z . ((z in A -> z in B) /\\ (z in B -> z in C)) -> (z in A -> z in C)' },
];

const STORAGE_KEY = 'monist_itp_session_v1';

const QUICK_TACTICS = [
  'intro', 'split', 'apply', 'exact', 'destruct', 'stratify', 'refl', 'simp', 'rw', 'have', 'cut', 'elevate', 'sc_cut', 'collapse_loop', 'schonfinkel', 'qed'
];

export function ReplConsole({ workerRef, onCommandExecuted }: ReplConsoleProps) {
  const [history, setHistory] = useState<{ type: 'input' | 'output' | 'error'; text: string }[]>([
    { type: 'output', text: '=== Monist Interactive Theorem Prover (ITP) ===' },
    { type: 'output', text: 'Type "help" for syntax reference, or click a 1-Click Starter Proof above.' }
  ]);
  const [inputValue, setInputValue] = useState('');
  const [proofState, setProofState] = useState<FormattedProofState | null>(null);
  const [isEvaluating, setIsEvaluating] = useState(false);
  const historyRef = useRef<HTMLDivElement>(null);
  const endOfLogRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const fileInputRef = useRef<HTMLInputElement>(null);
  const restoredRef = useRef<boolean>(false);

  useEffect(() => {
    if (historyRef.current) {
      historyRef.current.scrollTop = historyRef.current.scrollHeight;
    }
  }, [history, proofState]);

  const handleWorkerMessage = useCallback((e: MessageEvent) => {
    setIsEvaluating(false);
    if (e.data.type === 'REPL_UPDATE') {
      if (e.data.output_lines && e.data.output_lines.length > 0) {
        const newLines = e.data.output_lines.map((line: string) => ({ type: 'output' as const, text: line }));
        setHistory(prev => [...prev, ...newLines]);
      }
      if (e.data.error) {
        setHistory(prev => [...prev, { type: 'error', text: e.data.error }]);
      }
      if (typeof e.data.sessionJson === 'string') {
        try {
          window.localStorage.setItem(STORAGE_KEY, e.data.sessionJson);
        } catch {
          // Ignore storage quota or private-browsing errors
        }
      }
      setProofState(e.data.state || null);
    } else if (e.data.type === 'REPL_SESSION_EXPORT') {
      const jsonStr = typeof e.data.json === 'string' ? e.data.json : '';
      try {
        window.localStorage.setItem(STORAGE_KEY, jsonStr);
      } catch {
        // Ignore storage errors
      }
      if (e.data.download && jsonStr) {
        const blob = new Blob([jsonStr], { type: 'application/json' });
        const url = URL.createObjectURL(blob);
        const a = document.createElement('a');
        a.href = url;
        a.download = 'monist-session.json';
        document.body.appendChild(a);
        a.click();
        document.body.removeChild(a);
        URL.revokeObjectURL(url);
        setHistory(prev => [...prev, { type: 'output', text: 'Session exported to monist-session.json (and saved to browser storage).' }]);
      }
    } else if (e.data.type === 'REPL_ERROR') {
      setHistory(prev => [...prev, { type: 'error', text: e.data.error }]);
    }
  }, []);

  useEffect(() => {
    const worker = workerRef.current;
    worker?.addEventListener('message', handleWorkerMessage);
    if (worker && !restoredRef.current) {
      restoredRef.current = true;
      try {
        const saved = window.localStorage.getItem(STORAGE_KEY);
        if (saved) {
          worker.postMessage({
            id: Math.random().toString(),
            type: 'REPL_IMPORT_SESSION',
            json: saved,
            silent: true,
          });
          setHistory(prev => [...prev, { type: 'output', text: 'Restored saved ITP session from browser storage.' }]);
        }
      } catch {
        // Ignore localStorage access errors
      }
    }
    return () => {
      worker?.removeEventListener('message', handleWorkerMessage);
    };
  }, [workerRef, handleWorkerMessage]);

  const exportSessionFile = () => {
    setIsEvaluating(true);
    workerRef.current?.postMessage({
      id: Math.random().toString(),
      type: 'REPL_EXPORT_SESSION',
      download: true,
    });
  };

  const triggerLoadSessionFile = () => {
    fileInputRef.current?.click();
  };

  const handleSessionFileChange = (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    const reader = new FileReader();
    reader.onload = () => {
      const content = typeof reader.result === 'string' ? reader.result : '';
      if (!content) return;
      setIsEvaluating(true);
      workerRef.current?.postMessage({
        id: Math.random().toString(),
        type: 'REPL_IMPORT_SESSION',
        json: content,
        silent: false,
      });
    };
    reader.readAsText(file);
    e.target.value = '';
  };

  const executeCommandLine = (cmdStr: string) => {
    const trimmed = cmdStr.trim();
    if (!trimmed) return;

    if (onCommandExecuted) {
      onCommandExecuted(trimmed);
    }

    const head = trimmed.split(/\s+/)[0];
    if (head === 'save_session') {
      exportSessionFile();
      return;
    }
    if (head === 'load_session') {
      triggerLoadSessionFile();
      return;
    }

    setIsEvaluating(true);
    workerRef.current?.postMessage({
      id: Math.random().toString(),
      type: 'REPL_COMMAND',
      rawCmd: trimmed,
      line: trimmed,
    });
  };

  const focusGoalAt = (idx: number) => {
    setIsEvaluating(true);
    workerRef.current?.postMessage({
      id: Math.random().toString(),
      type: 'REPL_FOCUS_GOAL',
      index: idx,
    });
  };

  const cancelExecution = () => {
    if (workerRef.current) {
      workerRef.current.removeEventListener('message', handleWorkerMessage);
      workerRef.current.terminate();
      const fresh = new EvaluationWorker();
      fresh.addEventListener('message', handleWorkerMessage);
      workerRef.current = fresh;
      setHistory(prev => [...prev, { type: 'error', text: '[Execution Cancelled by User]' }]);
      setIsEvaluating(false);
    }
  };

  const resetSession = () => {
    try {
      window.localStorage.removeItem(STORAGE_KEY);
    } catch {
      // Ignore storage errors
    }
    workerRef.current?.postMessage({
      id: Math.random().toString(),
      type: 'REPL_RESET'
    });
    setHistory([
      { type: 'output', text: '=== Monist Interactive Theorem Prover (ITP) ===' },
      { type: 'output', text: 'Type "help" for syntax reference, or click a 1-Click Starter Proof above.' },
      { type: 'output', text: 'Session reset to default (saved browser state cleared).' }
    ]);
    setProofState(null);
    setInputValue('');
  };

  const onSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    if (!inputValue.trim() || isEvaluating) return;
    setHistory(prev => [...prev, { type: 'input', text: `ITP> ${inputValue}` }]);
    executeCommandLine(inputValue);
    setInputValue('');
  };

  const handleInputChange = (e: React.ChangeEvent<HTMLInputElement>) => {
    let val = e.target.value;
    val = val
      .replace(/forall/g, '∀')
      .replace(/exists/g, '∃')
      .replace(/<->/g, '↔')
      .replace(/->/g, '→')
      .replace(/\\\/|\/\\/g, (match) => (match === '/\\' ? '∧' : '∨'))
      .replace(/~/g, '¬')
      .replace(/\s+in\s+/g, ' ∈ ')
      .replace(/\s+subset\s+/g, ' ⊆ ');
    setInputValue(val);
  };

  const insertTactic = (tactic: string) => {
    setInputValue(prev => (prev ? `${prev} ${tactic}` : tactic));
    inputRef.current?.focus({ preventScroll: true });
  };

  const runQuickAction = (cmd: string) => {
    setHistory(prev => [...prev, { type: 'input', text: `ITP> ${cmd}` }]);
    executeCommandLine(cmd);
  };

  const renderFormulaTokens = (formula: string) => {
    const parts = formula.split(/([∀∃∧∨→↔¬∈⊆=()[\]{}]+|\s+)/g);
    return (
      <span>
        {parts.map((p, idx) => {
          if (!p) return null;
          if (['∧', '∨', '→', '↔'].includes(p)) {
            return <span key={idx} className="tok-connective">{p}</span>;
          }
          if (['∀', '∃', '∈', '⊆'].includes(p)) {
            return <span key={idx} className="tok-quantifier">{p}</span>;
          }
          if (['¬', '~'].includes(p)) {
            return <span key={idx} className="tok-neg">{p}</span>;
          }
          return <span key={idx} className="tok-var">{p}</span>;
        })}
      </span>
    );
  };

  const activeGoal = proofState?.goals && proofState.goals.length > 0 ? proofState.goals[0] : null;

  return (
    <div className="repl-ide-grid">
      {/* Column 1: Terminal & Controls */}
      <div className="editor-sidebar" style={{ display: 'flex', flexDirection: 'column', gap: '10px' }}>
        {/* 1-Click Starter Proofs */}
        <div className="starter-bar">
          <span className="starter-title">Starter Proofs:</span>
          {STARTER_PROOFS.map((st, i) => (
            <button
              key={i}
              type="button"
              className="starter-chip"
              onClick={() => runQuickAction(st.cmd)}
            >
              {st.name}
            </button>
          ))}
        </div>

        {/* Terminal Window */}
        <div className="repl-terminal">
          <div className="repl-history" ref={historyRef}>
            {history.map((entry, i) => (
              <div key={i} className={`repl-line repl-${entry.type}`}>
                {entry.text}
              </div>
            ))}
            <div ref={endOfLogRef} />
          </div>

          {/* Top-Right Scroll Button */}
          <button
            type="button"
            onClick={() => historyRef.current?.scrollBy({ top: -150, behavior: 'smooth' })}
            style={{ position: 'absolute', top: '15px', right: '12px', background: 'transparent', border: '1px solid #ccc', color: '#666', width: '22px', height: '22px', display: 'flex', alignItems: 'center', justifyContent: 'center', cursor: 'pointer', fontSize: '11px', borderRadius: '2px', zIndex: 10 }}
            onMouseEnter={e => { e.currentTarget.style.background = '#000'; e.currentTarget.style.color = '#fff'; }}
            onMouseLeave={e => { e.currentTarget.style.background = 'transparent'; e.currentTarget.style.color = '#666'; }}
            title="Scroll Up"
          >
            ▲
          </button>

          {/* Bottom-Right Scroll Button */}
          <button
            type="button"
            onClick={() => historyRef.current?.scrollBy({ top: 150, behavior: 'smooth' })}
            style={{ position: 'absolute', bottom: '15px', right: '12px', background: 'transparent', border: '1px solid #ccc', color: '#666', width: '22px', height: '22px', display: 'flex', alignItems: 'center', justifyContent: 'center', cursor: 'pointer', fontSize: '11px', borderRadius: '2px', zIndex: 10 }}
            onMouseEnter={e => { e.currentTarget.style.background = '#000'; e.currentTarget.style.color = '#fff'; }}
            onMouseLeave={e => { e.currentTarget.style.background = 'transparent'; e.currentTarget.style.color = '#666'; }}
            title="Scroll Down"
          >
            ▼
          </button>

          {/* Quick-Tactic Palette */}
          <div className="tactic-palette">
            {QUICK_TACTICS.map((tac, i) => (
              <button
                key={i}
                type="button"
                className="tactic-chip"
                onClick={() => insertTactic(tac)}
              >
                {tac}
              </button>
            ))}
          </div>

          {/* Prompt Form */}
          <form onSubmit={onSubmit} className="repl-input-form">
            <span className="repl-prompt">ITP&gt;</span>
            <input
              ref={inputRef}
              type="text"
              className="repl-input-field"
              value={inputValue}
              onChange={handleInputChange}
              placeholder="Enter tactic or command (e.g. intro H, sc_cut Omega, stratify, qed)..."
              disabled={isEvaluating}
            />
            {isEvaluating ? (
              <button
                type="button"
                onClick={cancelExecution}
                className="btn-primary rounded-0"
                style={{ padding: '0.4rem 0.8rem', backgroundColor: '#dc3545', borderColor: '#dc3545', color: 'white', minWidth: '70px' }}
              >
                Cancel
              </button>
            ) : (
              <div style={{ display: 'flex', gap: '4px' }}>
                <button
                  type="button"
                  onClick={exportSessionFile}
                  className="btn-secondary rounded-0"
                  style={{ padding: '0.4rem 0.6rem', backgroundColor: '#f0f0f0', borderColor: '#ccc', color: '#333', fontSize: '0.8rem' }}
                  title="Export current ITP session to JSON"
                >
                  Save
                </button>
                <button
                  type="button"
                  onClick={triggerLoadSessionFile}
                  className="btn-secondary rounded-0"
                  style={{ padding: '0.4rem 0.6rem', backgroundColor: '#f0f0f0', borderColor: '#ccc', color: '#333', fontSize: '0.8rem' }}
                  title="Load an ITP session from JSON"
                >
                  Load
                </button>
                <button
                  type="button"
                  onClick={resetSession}
                  className="btn-secondary rounded-0"
                  style={{ padding: '0.4rem 0.6rem', backgroundColor: '#f0f0f0', borderColor: '#ccc', color: '#333', fontSize: '0.8rem' }}
                  title="Reset proof state and session back to default"
                >
                  Reset
                </button>
              </div>
            )}
          </form>
          <input
            ref={fileInputRef}
            type="file"
            accept=".json,application/json"
            onChange={handleSessionFileChange}
            style={{ display: 'none' }}
          />
        </div>

        <SyntaxToolkit onInsert={(code) => setInputValue(prev => prev + code)} />
      </div>

      {/* Column 2: Advanced Proof State Infoview */}
      <div className="proof-sidebar">
        <div className="repl-sidebar panel-card" style={{ flex: 1, overflowY: 'auto' }}>
          {/* Infoview Header */}
          <div className="infoview-header">
            <h3>Active Proof State</h3>
            {proofState && (
              <span className={`strat-badge ${proofState.is_stratified ? 'stratified' : 'collision'}`}>
                {proofState.is_stratified ? `● STRATIFIED (MCM ${proofState.mcm.toFixed(2)})` : `▲ COLLISION (MCM ${proofState.mcm.toFixed(2)})`}
              </span>
            )}
          </div>

          {/* Proof State Content */}
          <div className="proof-state-box">
            {!proofState || !proofState.goals || proofState.goals.length === 0 ? (
              <div style={{ color: '#666', fontStyle: 'italic', padding: '10px 0' }}>
                No active proof. Type <code>theorem &lt;name&gt; &lt;formula&gt;</code> or click a Starter Proof above.
              </div>
            ) : (
              <div>
                {/* Multi-Goal Navigation Tabs */}
                {proofState.goals.length > 1 && (
                  <div className="goal-tabs">
                    {proofState.goals.map((_, idx) => (
                      <button
                        key={idx}
                        type="button"
                        className={`goal-tab ${idx === 0 ? 'active' : ''}`}
                        onClick={() => {
                          if (idx > 0) {
                            focusGoalAt(idx);
                          }
                        }}
                      >
                        Goal {idx + 1}{idx === 0 ? ' (Active)' : ''}
                      </button>
                    ))}
                  </div>
                )}

                {/* Hypotheses Context */}
                {activeGoal && (
                  <>
                    <div className="context-section-title">Context &amp; Hypotheses ({activeGoal.ctx.length})</div>
                    {activeGoal.ctx.length === 0 ? (
                      <div style={{ color: '#999', fontSize: '0.8rem', fontStyle: 'italic', marginBottom: '8px' }}>
                        (Empty context)
                      </div>
                    ) : (
                      activeGoal.ctx.map((hyp, i) => {
                        const isVar = hyp.name.length === 1 && !hyp.formula.includes('→') && !hyp.formula.includes('∧');
                        const hasImpl = hyp.formula.includes('→');
                        const hasConj = hyp.formula.includes('∧');
                        const hasEq = hyp.formula.includes('=');
                        const matchesTarget = hyp.formula === activeGoal.target;

                        return (
                          <div key={i} className="hyp-row">
                            <div className="hyp-left">
                              <span className={isVar ? 'tag-var' : 'tag-hyp'}>{isVar ? 'VAR' : 'HYP'}</span>
                              <span className="hyp-name">{hyp.name}</span> : <span>{renderFormulaTokens(hyp.formula)}</span>
                            </div>
                            <div className="hyp-actions">
                              {matchesTarget && (
                                <button type="button" className="hyp-action-btn" onClick={() => runQuickAction(`exact ${hyp.name}`)}>
                                  Exact
                                </button>
                              )}
                              {hasImpl && (
                                <button type="button" className="hyp-action-btn" onClick={() => runQuickAction(`apply ${hyp.name}`)}>
                                  Apply
                                </button>
                              )}
                              {hasConj && (
                                <button type="button" className="hyp-action-btn" onClick={() => runQuickAction(`destruct ${hyp.name} ${hyp.name}_l ${hyp.name}_r`)}>
                                  Destruct
                                </button>
                              )}
                              {hasEq && (
                                <button type="button" className="hyp-action-btn" onClick={() => runQuickAction(`rw ${hyp.name}`)}>
                                  Rewrite
                                </button>
                              )}
                            </div>
                          </div>
                        );
                      })
                    )}

                    {/* Turnstile Divider & Target */}
                    <div className="goal-divider-line">
                      <span className="turnstile">⊢ Target</span>
                    </div>

                    <div className="target-row">
                      {renderFormulaTokens(activeGoal.target)}
                    </div>
                  </>
                )}
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
