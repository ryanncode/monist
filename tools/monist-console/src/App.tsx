import { useState, useEffect, useRef, useCallback, useMemo } from 'react';
import ReactFlow, { Background, Controls, MarkerType } from 'reactflow';
import type { Node, Edge } from 'reactflow';
import 'reactflow/dist/style.css';
import EvaluationWorker from './worker?worker';
import { ReplConsole } from './ReplConsole';
import { SyntaxToolkit } from './SyntaxToolkit';
import {
  GuidedTutorialBox,
  TUTORIAL_QUINE_ATOM,
  TUTORIAL_ITP_BASICS,
  TUTORIAL_ITP_SUBSET_TRANS,
  TUTORIAL_ITP_DISTRIBUTIVITY,
  TUTORIAL_ITP_STRATEGIC_CUT,
} from './GuidedTutorial';
import type { TutorialStep } from './GuidedTutorial';
import './index.css';

interface GraphNodeDto {
  id: number;
  label: string;
  scope: number;
  depth?: number | null;
  scc: number;
  in_cycle: boolean;
}

interface GraphEdgeDto {
  id: string;
  source: number;
  target: number;
  weight: number;
  in_comp: boolean;
  in_cycle: boolean;
}

interface EvalStats {
  isStratified?: boolean;
  iterations?: number;
  mcm?: number;
  isNfp?: boolean;
  isNfi?: boolean;
  scActions?: string[];
  collisionTrace?: string | null;
  nodes?: GraphNodeDto[];
  edges?: GraphEdgeDto[];
  error?: string;
}

const QuartoNavbar = () => {
  const [isOpen, setIsOpen] = useState(false);
  const [isVisible, setIsVisible] = useState(true);
  const [lastScrollY, setLastScrollY] = useState(0);

  useEffect(() => {
    const handleScroll = () => {
      const currentScrollY = window.scrollY;
      if (currentScrollY > lastScrollY && currentScrollY > 100) {
        setIsVisible(false);
      } else {
        setIsVisible(true);
      }
      setLastScrollY(currentScrollY);
    };

    window.addEventListener('scroll', handleScroll, { passive: true });
    return () => window.removeEventListener('scroll', handleScroll);
  }, [lastScrollY]);

  return (
    <header
      id="quarto-header"
      className="headroom fixed-top"
      style={{
        transform: isVisible ? 'translateY(0)' : 'translateY(-100%)',
        transition: 'transform 0.3s ease-in-out',
        background: '#ffffff',
        borderBottom: '1px solid #eaeaea',
      }}
    >
      <nav className="navbar navbar-expand-lg" data-bs-theme="light">
        <div className="navbar-container container-fluid px-3 px-lg-5">
          <button
            className="navbar-toggler"
            type="button"
            onClick={() => setIsOpen(!isOpen)}
            aria-controls="navbarCollapse"
            aria-expanded={isOpen}
            aria-label="Toggle navigation"
          >
            <span className="navbar-toggler-icon"></span>
          </button>
          <div className="navbar-brand-container mx-auto">
            <a className="navbar-brand" href="/index.html">
              <span className="navbar-title" style={{ fontWeight: 700 }}>First Synthesis</span>
            </a>
          </div>
          <div className={`navbar-collapse collapse ${isOpen ? 'show' : ''}`} id="navbarCollapse">
            <ul className="navbar-nav navbar-nav-scroll me-auto">
              <li className="nav-item"><a className="nav-link" href="/monist.html">Monist</a></li>
              <li className="nav-item"><a className="nav-link active" href="/console/">Console</a></li>
              <li className="nav-item"><a className="nav-link" href="/nf-sketches.html">NF-Sketches</a></li>
              <li className="nav-item"><a className="nav-link" href="/docs.html">Docs</a></li>
            </ul>
            <ul className="navbar-nav navbar-nav-scroll ms-auto">
              <li className="nav-item"><a className="nav-link" href="/whitepaper.html">Whitepaper</a></li>
              <li className="nav-item"><a className="nav-link" href="/usage.html">Licensing</a></li>
              <li className="nav-item"><a className="nav-link" href="/about.html">About</a></li>
              <li className="nav-item compact"><a className="nav-link" href="https://github.com/ryanncode/first-synth"><i className="bi bi-github"></i></a></li>
            </ul>
          </div>
        </div>
      </nav>
    </header>
  );
};

const hasFiniteDepth = (d: number | null | undefined): d is number =>
  typeof d === 'number' && Number.isFinite(d);

// Live ReactFlow topology view driven directly by WASM GraphArena nodes/edges
const GraphView = ({ stats }: { stats: EvalStats | null }) => {
  const { flowNodes, flowEdges, graphKey } = useMemo(() => {
    if (!stats || stats.error || !stats.nodes) {
      return { flowNodes: [] as Node[], flowEdges: [] as Edge[], graphKey: 'empty' };
    }

    // Group nodes by depth (or elliptical layout when UNSAT / no depth assignment)
    const byLevel = new Map<number, GraphNodeDto[]>();
    const hasDepths = stats.nodes.some(n => hasFiniteDepth(n.depth));

    if (hasDepths) {
      for (const n of stats.nodes) {
        if (hasFiniteDepth(n.depth)) {
          const arr = byLevel.get(n.depth) ?? [];
          arr.push(n);
          byLevel.set(n.depth, arr);
        }
      }
    }

    const unlayered = stats.nodes.filter(n => !hasFiniteDepth(n.depth));
    const totalUnlayered = Math.max(unlayered.length, 1);
    const radiusX = Math.max(160, totalUnlayered * 42);
    const radiusY = Math.max(100, totalUnlayered * 26);

    const nodes: Node[] = stats.nodes.map((n) => {
      let x = 0;
      let y = 0;
      if (hasDepths && hasFiniteDepth(n.depth)) {
        const peers = byLevel.get(n.depth) ?? [n];
        const col = peers.findIndex(p => p.id === n.id);
        x = (col - (peers.length - 1) / 2) * 180 + 220;
        y = -n.depth * 100 + 220;
      } else {
        const uIdx = Math.max(0, unlayered.findIndex(u => u.id === n.id));
        const angle = (2 * Math.PI * uIdx) / totalUnlayered - Math.PI / 2;
        x = Math.cos(angle) * radiusX + 240;
        y = Math.sin(angle) * radiusY + 180;
      }

      const depthTag = hasFiniteDepth(n.depth) ? `d=${n.depth}` : 'cyclic';
      return {
        id: String(n.id),
        position: { x, y },
        zIndex: n.in_cycle ? 10 : 1,
        data: { label: `${n.label} (${depthTag}, SCC#${n.scc})` },
        style: {
          border: n.in_cycle ? '2px solid #d32f2f' : '1.5px solid #111111',
          background: n.in_cycle ? '#ffebee' : '#ffffff',
          color: n.in_cycle ? '#b71c1c' : '#111111',
          borderRadius: 4,
          fontSize: 12,
          fontFamily: 'Fira Code, monospace',
          padding: '6px 10px',
          fontWeight: n.in_cycle ? 700 : 500,
        },
      };
    });

    const edges: Edge[] = (stats.edges ?? []).map(e => ({
      id: e.id,
      source: String(e.source),
      target: String(e.target),
      label: `${e.weight >= 0 ? '+' : ''}${e.weight}`,
      animated: e.in_cycle,
      style: {
        stroke: e.in_cycle ? '#d32f2f' : e.weight < 0 ? '#555555' : '#111111',
        strokeWidth: e.in_cycle ? 2.5 : 1.5,
      },
      labelStyle: {
        fill: e.in_cycle ? '#b71c1c' : '#333333',
        fontWeight: e.in_cycle ? 700 : 500,
        fontSize: 11,
      },
      markerEnd: {
        type: MarkerType.ArrowClosed,
        color: e.in_cycle ? '#d32f2f' : '#111111',
      },
    }));

    const key = `${stats.isStratified ? '1' : '0'}:${nodes.map(n => `${n.id}@${n.data.label}`).join(',')}:${edges.map(e => e.id).join(',')}`;
    return { flowNodes: nodes, flowEdges: edges, graphKey: key };
  }, [stats]);

  if (!stats) {
    return (
      <div className="graph-view-container">
        <p style={{ color: '#888', fontStyle: 'italic' }}>Awaiting constraint graph topology...</p>
      </div>
    );
  }

  if (stats.error) {
    return (
      <div className="graph-view-container">
        <p style={{ color: '#d32f2f', fontStyle: 'italic' }}>Parse / Evaluation Error: {stats.error}</p>
      </div>
    );
  }

  const isStable = Boolean(stats.isStratified);

  return (
    <div className="graph-view-container" style={{ width: '100%', height: '340px', position: 'relative' }}>
      {flowNodes.length === 0 ? (
        <p style={{ color: '#666', fontStyle: 'italic' }}>No variables extracted.</p>
      ) : (
        <ReactFlow
          key={graphKey}
          nodes={flowNodes}
          edges={flowEdges}
          fitView
          fitViewOptions={{ padding: 0.25 }}
          nodesConnectable={false}
          elementsSelectable
        >
          <Background gap={16} size={1} color="#e5e5e5" />
          <Controls showInteractive={false} />
        </ReactFlow>
      )}
      <div
        style={{
          position: 'absolute',
          top: '10px',
          right: '15px',
          color: isStable ? 'var(--mono-black)' : 'var(--mono-red)',
          background: 'rgba(255,255,255,0.92)',
          padding: '2px 8px',
          border: `1px solid ${isStable ? '#111' : '#d32f2f'}`,
          fontSize: '0.75rem',
          fontWeight: 700,
          zIndex: 5,
        }}
      >
        {isStable ? 'TOPOLOGY: STRATIFIED' : 'EXTENSIONALITY COLLISION'}
      </div>
    </div>
  );
};

interface TacticalChallenge {
  title: string;
  desc: string;
  starterFormula: string;
  verify: (query: string, stats: EvalStats, useSCBedrock: boolean, smtWitness: string | null) => boolean;
}

const CHALLENGES: TacticalChallenge[] = [
  {
    title: 'Level 1: Universal Set SC Bedrock',
    desc: 'Evaluate `V in V` with SC-Bedrock enabled, then uncheck SC-Bedrock to switch to strict pure Quine NF and observe the Extensionality Collision.',
    starterFormula: 'V in V',
    verify: (q, s, useSC) =>
      /\bV\s*(in|∈|e)\s*V\b/.test(q) && !useSC && s.isStratified === false && (s.iterations ?? -1) === 0,
  },
  {
    title: 'Level 2: The Extensionality Trap',
    desc: 'Evaluate `{x | ~(x in x)} in {x | ~(x in x)}` and inspect the Graph View to see the red -1 self-loop that halts evaluation at 0 safe iterations.',
    starterFormula: '{x | ~(x in x)} in {x | ~(x in x)}',
    verify: (q, s) =>
      q.includes('{') && s.isStratified === false && (s.iterations ?? -1) === 0 && Boolean(s.nodes?.some(n => n.in_cycle)),
  },
  {
    title: 'Level 3: Comprehension Boundary Protection',
    desc: 'Even when `V` is declared in SC-Bedrock, evaluate `{V | V in V}` to verify that comprehension interiors remain strictly stratified.',
    starterFormula: '{V | V in V}',
    verify: (q, s, useSC) =>
      /\{\s*V\s*\|/.test(q) && useSC && s.isStratified === false,
  },
  {
    title: 'Level 4: Quine Type-Level Ordered Pairs',
    desc: 'Compare Kuratowski pairs `{{x}, {x, y}} = {{a}, {a, b}}` against Quine flat pairs `QPair(p, x, y) /\\ QProj1(x, p) /\\ QProj2(y, p)` in the Graph View.',
    starterFormula: 'QPair(p, x, y) /\\ QProj1(x, p) /\\ QProj2(y, p)',
    verify: (q, s) => {
      if (!q.includes('QPair') || s.isStratified !== true || !s.nodes || s.nodes.length < 3) return false;
      const depths = s.nodes.map(n => n.depth).filter(hasFiniteDepth);
      return depths.length >= 3 && depths.every(d => d === depths[0]);
    },
  },
  {
    title: 'Level 5: Strict Stratum Contradiction',
    desc: 'Construct an asymmetric stratum contradiction `x < y /\\ y < x` and inspect the certified negative cycle in the SMT-LIB v2 Formal Witness tab.',
    starterFormula: 'x < y /\\ y < x',
    verify: (q, s, _useSC, smt) =>
      q.includes('<') && s.isStratified === false && Boolean(smt && smt.includes(':status unsat') && smt.includes(':negative-cycle')),
  },
];

export default function App() {
  const [appMode, setAppMode] = useState<'checker' | 'repl'>('checker');
  const [tokens, setTokens] = useState<string[]>(['forall', 'x', '.', 'x', '=', 'x']);
  const query = tokens.join(' ');
  const [smtWitness, setSmtWitness] = useState<string | null>(null);
  const [stats, setStats] = useState<EvalStats | null>(null);
  const [activeChallenge, setActiveChallenge] = useState<number | null>(null);
  const [completedChallenges, setCompletedChallenges] = useState<Record<number, boolean>>({});
  const [activeTab, setActiveTab] = useState<'smt' | 'stats' | 'graph'>('smt');
  const [isEvaluating, setIsEvaluating] = useState(false);
  const [activeTutorial, setActiveTutorial] = useState<TutorialStep[] | null>(null);
  const [lastEvaluatedQuery, setLastEvaluatedQuery] = useState<string>('');

  const workerRef = useRef<Worker | null>(null);
  const reqIdRef = useRef<number>(0);
  const debounceTimerRef = useRef<number | null>(null);

  // Real Engine Settings wired directly to WASM evaluate_formula_with_options
  const [useSCBedrock, setUseSCBedrock] = useState(true);
  const [traceTopology, setTraceTopology] = useState(false);
  const [scConstants, setScConstants] = useState('V');

  useEffect(() => {
    workerRef.current = new EvaluationWorker();
    return () => workerRef.current?.terminate();
  }, []);

  const scheduleEval = useCallback(
    (q: string) => {
      if (!workerRef.current) return;
      reqIdRef.current += 1;
      const currentReqId = reqIdRef.current;

      setIsEvaluating(true);
      const worker = workerRef.current;

      let timeoutId = 0;

      worker.onmessage = (e) => {
        const { id, success, data, error } = e.data;
        if (id !== reqIdRef.current) return;

        clearTimeout(timeoutId);

        if (!success) {
          setSmtWitness(null);
          setStats({ error });
          setIsEvaluating(false);
          return;
        }

        const s: EvalStats = {
          isStratified: data.is_stratified,
          iterations: data.max_k_iterations,
          mcm: data.mcm,
          isNfp: data.is_nfp,
          isNfi: data.is_nfi,
          scActions: data.sc_actions ?? [],
          collisionTrace: data.collision_trace ?? null,
          nodes: data.nodes ?? [],
          edges: data.edges ?? [],
        };
        setSmtWitness(data.smt_witness || 'No witness generated.');
        setStats(s);
        setIsEvaluating(false);
      };

      worker.postMessage({
        id: currentReqId,
        query: q,
        useSCBedrock,
        traceTopology,
        scConstants,
      });
      setLastEvaluatedQuery(q);

      timeoutId = window.setTimeout(() => {
        if (reqIdRef.current === currentReqId) {
          workerRef.current?.terminate();
          workerRef.current = new EvaluationWorker();
          setSmtWitness(null);
          setStats({ error: 'Worker timeout (evaluation took too long)' });
          setIsEvaluating(false);
        }
      }, 5000);
    },
    [useSCBedrock, traceTopology, scConstants]
  );

  const runEval = useCallback(
    (q: string) => {
      if (debounceTimerRef.current) {
        clearTimeout(debounceTimerRef.current);
      }
      debounceTimerRef.current = window.setTimeout(() => {
        scheduleEval(q);
      }, 50);
    },
    [scheduleEval]
  );

  useEffect(() => {
    if (appMode === 'checker') {
      runEval(tokens.join(' '));
    }
  }, [tokens, useSCBedrock, traceTopology, scConstants, appMode, runEval]);

  useEffect(() => {
    if (appMode !== 'checker' || !stats || stats.error) return;
    setCompletedChallenges(prev => {
      let changed = false;
      const next = { ...prev };
      CHALLENGES.forEach((chal, idx) => {
        if (!next[idx] && chal.verify(lastEvaluatedQuery, stats, useSCBedrock, smtWitness)) {
          next[idx] = true;
          changed = true;
        }
      });
      return changed ? next : prev;
    });
  }, [appMode, stats, lastEvaluatedQuery, useSCBedrock, smtWitness]);

  const cancelExecution = useCallback(() => {
    if (workerRef.current) {
      workerRef.current.terminate();
      workerRef.current = new EvaluationWorker();
      reqIdRef.current += 1;
      setSmtWitness(null);
      setStats({ error: 'Execution cancelled by user.' });
      setIsEvaluating(false);
    }
  }, []);

  const handleRun = () => runEval(query);
  const loadExample = (formula: string) => setTokens([formula]);
  const insertSyntax = (code: string) => setTokens(prev => [...prev, code]);
  const backspaceSyntax = () => setTokens(prev => prev.slice(0, -1));
  const clearSyntax = () => setTokens([]);

  const handleQueryChange = (e: React.ChangeEvent<HTMLTextAreaElement>) => {
    let val = e.target.value;
    val = val.replace(/forall/g, '∀').replace(/exists/g, '∃').replace(/<->/g, '↔').replace(/->/g, '→');
    setTokens([val]);
  };

  return (
    <>
      <QuartoNavbar />
      <div className="container">
        <div className="hero-section">
          <h1>Monist Console</h1>
          <p className="lead" style={{ fontSize: '1.15rem', fontWeight: 300, maxWidth: '800px', marginBottom: '2rem' }}>
            Spatial graph stratification, certified SMT-LIB v2 witnesses, and interactive NF theorem proving.
          </p>
        </div>

        <div className="app-mode-tabs" style={{ marginBottom: '20px' }}>
          <button
            className={`tab-btn ${appMode === 'checker' ? 'active' : ''}`}
            onClick={() => {
              setAppMode('checker');
              setActiveTutorial(null);
            }}
            style={{ fontSize: '1.1rem', padding: '10px 20px' }}
          >
            Automated Bounds Checker
          </button>
          <button
            className={`tab-btn ${appMode === 'repl' ? 'active' : ''}`}
            onClick={() => {
              setAppMode('repl');
              setActiveTutorial(null);
            }}
            style={{ fontSize: '1.1rem', padding: '10px 20px' }}
          >
            Interactive Prover REPL
          </button>
        </div>

        {appMode === 'repl' && (
          <ReplConsole workerRef={workerRef} onCommandExecuted={setLastEvaluatedQuery} />
        )}

        {appMode === 'checker' && (
          <>
            {activeChallenge !== null && (
              <div className="active-challenge-box">
                <h4>
                  {CHALLENGES[activeChallenge].title}{' '}
                  {completedChallenges[activeChallenge] && (
                    <span style={{ color: '#2e7d32', fontSize: '0.85rem', marginLeft: '8px' }}>
                      ✓ Verified
                    </span>
                  )}
                </h4>
                <p>{CHALLENGES[activeChallenge].desc}</p>
                <div style={{ display: 'flex', gap: '8px', flexWrap: 'wrap' }}>
                  <button
                    className="btn-secondary rounded-0"
                    style={{ padding: '0.25rem 0.75rem', fontSize: '0.85rem' }}
                    onClick={() => loadExample(CHALLENGES[activeChallenge].starterFormula)}
                  >
                    Load Starter Formula
                  </button>
                  <button className="btn-close-challenge" onClick={() => setActiveChallenge(null)}>
                    Dismiss Challenge
                  </button>
                </div>
              </div>
            )}

            <div className="ide-grid">
              {/* Column 1: Editor, Settings & Syntax */}
              <div className="editor-sidebar">
                <div className="editor-section">
                  <textarea
                    id="formula-query-input"
                    name="formulaQuery"
                    className="query-input"
                    value={query}
                    onChange={handleQueryChange}
                    placeholder="Enter formal logic here (e.g. forall x . x = x)..."
                    rows={6}
                    spellCheck={false}
                  />
                  <div className="tools-bar" style={{ display: 'flex', flexDirection: 'column', gap: '10px', alignItems: 'stretch' }}>
                    <button
                      className="btn-primary rounded-0"
                      onClick={handleRun}
                      disabled={isEvaluating}
                      style={{ padding: '0.4rem 1rem', margin: 0, borderRadius: 0 }}
                    >
                      {isEvaluating ? 'Evaluating...' : 'Evaluate'}
                    </button>
                    <div style={{ display: 'flex', flexDirection: 'row', gap: '10px', flexWrap: 'wrap' }}>
                      <button className="btn-secondary rounded-0" style={{ flex: 1, padding: '0.4rem 1rem', borderRadius: 0 }} onClick={backspaceSyntax}>
                        &#9003; Backspace
                      </button>
                      <button className="btn-secondary rounded-0" style={{ flex: 1, padding: '0.4rem 1rem', borderRadius: 0 }} onClick={clearSyntax}>
                        Clear
                      </button>
                      <button
                        className="btn-primary rounded-0"
                        onClick={cancelExecution}
                        disabled={!isEvaluating}
                        style={{
                          flex: 1,
                          padding: '0.4rem 1rem',
                          margin: 0,
                          borderRadius: 0,
                          backgroundColor: isEvaluating ? '#dc3545' : '#6c757d',
                          borderColor: isEvaluating ? '#dc3545' : '#6c757d',
                          color: 'white',
                        }}
                      >
                        Cancel
                      </button>
                    </div>
                  </div>
                </div>

                <SyntaxToolkit onInsert={insertSyntax} />
              </div>

              {/* Column 2: Output Panels */}
              <div className="output-section panel-card">
                <div
                  className="engine-toggles"
                  style={{
                    display: 'grid',
                    gridTemplateColumns: '1fr 1fr',
                    gap: '10px',
                    paddingBottom: '10px',
                    borderBottom: '1px solid var(--border-color)',
                    marginBottom: '10px',
                    alignItems: 'center',
                  }}
                >
                  <label className="tool-toggle" style={{ whiteSpace: 'nowrap' }}>
                    <input
                      id="toggle-sc-bedrock"
                      name="useSCBedrock"
                      type="checkbox"
                      checked={useSCBedrock}
                      onChange={e => setUseSCBedrock(e.target.checked)}
                    />{' '}
                    SC-Bedrock (V ∈ V)
                  </label>
                  <label className="tool-toggle" style={{ whiteSpace: 'nowrap' }}>
                    <input
                      id="toggle-trace-topology"
                      name="traceTopology"
                      type="checkbox"
                      checked={traceTopology}
                      onChange={e => setTraceTopology(e.target.checked)}
                    />{' '}
                    Trace Tarjan / Karp
                  </label>
                  <label
                    className="tool-toggle"
                    style={{ gridColumn: '1 / span 2', display: 'flex', alignItems: 'center', gap: '8px', fontSize: '0.85rem' }}
                  >
                    <span>SC Constants:</span>
                    <input
                      id="sc-constants-input"
                      name="scConstants"
                      type="text"
                      value={scConstants}
                      disabled={!useSCBedrock}
                      onChange={e => setScConstants(e.target.value)}
                      placeholder="V, Omega"
                      style={{
                        flex: 1,
                        padding: '2px 6px',
                        fontFamily: 'Fira Code, monospace',
                        fontSize: '0.8rem',
                        border: '1px solid #ccc',
                      }}
                    />
                  </label>
                </div>

                <div className="tabs-header">
                  <button className={`tab-btn ${activeTab === 'smt' ? 'active' : ''}`} onClick={() => setActiveTab('smt')}>
                    Formal Witness
                  </button>
                  <button className={`tab-btn ${activeTab === 'stats' ? 'active' : ''}`} onClick={() => setActiveTab('stats')}>
                    Execution Stats
                  </button>
                  <button className={`tab-btn ${activeTab === 'graph' ? 'active' : ''}`} onClick={() => setActiveTab('graph')}>
                    Graph View ({stats?.nodes?.length ?? 0})
                  </button>
                </div>

                <div className="tab-content">
                  {activeTab === 'smt' && (
                    <pre className="smt-output">{smtWitness || 'Awaiting evaluation...'}</pre>
                  )}

                  {activeTab === 'stats' && (
                    <div className="stats-list">
                      {stats ? (
                        stats.error ? (
                          <div className="error-box">{stats.error}</div>
                        ) : (
                          <>
                            <div className="stat-item">
                              <span className="stat-label">Stratified Topology</span>
                              <span className={`stat-value ${stats.isStratified ? 'success' : 'error'}`}>
                                {stats.isStratified ? 'YES' : 'NO'}
                              </span>
                            </div>
                            <div className="stat-item">
                              <span className="stat-label">
                                Max K-Iterations{' '}
                                <span
                                  className="tooltip-wrap"
                                  data-tooltip="Bounded iteration budget computed from the constraint graph."
                                >
                                  ?
                                </span>
                              </span>
                              <span className="stat-value">{stats.iterations ?? 0}</span>
                            </div>
                            <div className="stat-item">
                              <span className="stat-label">
                                Minimum Cycle Mean (MCM){' '}
                                <span
                                  className="tooltip-wrap"
                                  data-tooltip="Karp's MCM detects negative-weight cycles (< 0 = Extensionality Collision)."
                                >
                                  ?
                                </span>
                              </span>
                              <span className={`stat-value ${(stats.mcm ?? 0) < 0 ? 'error' : ''}`}>
                                {(stats.mcm ?? 0).toFixed(4)}
                              </span>
                            </div>
                            <div className="stat-item">
                              <span className="stat-label">Subsystems (NFP / NFI)</span>
                              <span className="stat-value">
                                {stats.isNfp ? 'NFP' : '—'} / {stats.isNfi ? 'NFI' : '—'}
                              </span>
                            </div>
                            <div className="stat-item">
                              <span className="stat-label">Graph Size</span>
                              <span className="stat-value">
                                {stats.nodes?.length ?? 0} nodes, {stats.edges?.length ?? 0} edges
                              </span>
                            </div>
                            {stats.scActions && stats.scActions.length > 0 && (
                              <div className="stat-item" style={{ flexDirection: 'column', alignItems: 'flex-start', gap: '4px' }}>
                                <span className="stat-label">SC Bedrock Neutralizations</span>
                                {stats.scActions.map((act, idx) => (
                                  <code key={idx} style={{ fontSize: '0.8rem' }}>{act}</code>
                                ))}
                              </div>
                            )}
                            {stats.collisionTrace && (
                              <div className="error-box" style={{ marginTop: '8px', whiteSpace: 'pre-wrap' }}>
                                {stats.collisionTrace}
                              </div>
                            )}
                          </>
                        )
                      ) : (
                        <p style={{ color: '#888', fontStyle: 'italic' }}>
                          {isEvaluating ? 'Evaluating Formula...' : 'Awaiting evaluation...'}
                        </p>
                      )}
                    </div>
                  )}

                  {activeTab === 'graph' && <GraphView stats={stats} />}
                </div>
              </div>
            </div>
          </>
        )}

        {activeTutorial && (
          <GuidedTutorialBox lastCommand={lastEvaluatedQuery} lastStats={stats} tutorial={activeTutorial} />
        )}

        {/* Bottom Dashboard */}
        <div className="dashboard-grid">
          <div className="dashboard-card panel-card" style={appMode === 'repl' ? { maxWidth: '480px' } : undefined}>
            <h3>Guided Tutorials</h3>
            <div className="tutorial-list">
              {appMode === 'repl' ? (
                <>
                  <button className="btn-tut" onClick={() => setActiveTutorial(TUTORIAL_ITP_BASICS)}>
                    Your First Proof (x = y → x = y)
                  </button>
                  <button className="btn-tut" onClick={() => setActiveTutorial(TUTORIAL_ITP_SUBSET_TRANS)}>
                    Transitivity of Subset
                  </button>
                  <button className="btn-tut" onClick={() => setActiveTutorial(TUTORIAL_ITP_DISTRIBUTIVITY)}>
                    Distributivity (Intersection/Union)
                  </button>
                  <button className="btn-tut" onClick={() => setActiveTutorial(TUTORIAL_ITP_STRATEGIC_CUT)}>
                    Strategic Cut (Bounding Union)
                  </button>
                </>
              ) : (
                <>
                  <button className="btn-tut" onClick={() => setActiveTutorial(TUTORIAL_QUINE_ATOM)}>
                    Interactive: V ∈ V &amp; Russell&apos;s Paradox
                  </button>
                  <button className="btn-tut" onClick={() => { setAppMode('checker'); loadExample('forall x . x = x'); }}>
                    ZFC Well-Founded Identity
                  </button>
                  <button className="btn-tut" onClick={() => { setAppMode('checker'); loadExample('{x | ~(x in x)} in {x | ~(x in x)}'); }}>
                    Russell&apos;s Paradox (Collision)
                  </button>
                  <button className="btn-tut" onClick={() => { setAppMode('checker'); loadExample('V in V'); }}>
                    Universal Set V ∈ V (SC Bedrock)
                  </button>
                  <button className="btn-tut" onClick={() => { setAppMode('checker'); loadExample('Omega = {Omega}'); }}>
                    Quine Atom (Strict Comprehension Check)
                  </button>
                  <button className="btn-tut" onClick={() => { setAppMode('checker'); loadExample('{{x}, {x, y}} = {{a}, {a, b}}'); }}>
                    Kuratowski Ordered Pair
                  </button>
                  <button className="btn-tut" onClick={() => { setAppMode('checker'); loadExample('QPair(p, x, y) /\\ QProj1(x, p) /\\ QProj2(y, p)'); }}>
                    Quine Flat Ordered Pair
                  </button>
                  <button className="btn-tut" onClick={() => { setAppMode('checker'); loadExample('x < y /\\ y < x'); }}>
                    Burali-Forti Strict Stratum Cycle
                  </button>
                </>
              )}
            </div>
          </div>

          {appMode === 'checker' && (
            <div className="dashboard-card panel-card">
              <h3>Tactical Challenges</h3>
              <div className="tutorial-list">
                {CHALLENGES.map((chal, i) => (
                  <button
                    key={i}
                    className="btn-tut"
                    onClick={() => {
                      setActiveChallenge(i);
                      window.scrollTo(0, 0);
                    }}
                  >
                    {completedChallenges[i] ? `✓ ${chal.title}` : chal.title}
                  </button>
                ))}
              </div>
            </div>
          )}
        </div>
      </div>
    </>
  );
}
