import React from 'react';

export const SYNTAX_GROUPS = [
  {
    label: 'Quantifiers',
    items: [
      { code: '∀', desc: 'Universal Quantifier (forall)' },
      { code: '∃', desc: 'Existential Quantifier (exists)' },
    ]
  },
  {
    label: 'Core Logic',
    items: [
      { code: '~', desc: 'Logical NOT (¬)' },
      { code: '/\\', desc: 'Logical AND (∧)' },
      { code: '\\/', desc: 'Logical OR (∨)' },
      { code: '→', desc: 'Implication (->)' },
      { code: '↔', desc: 'Biconditional (<->)' },
    ]
  },
  {
    label: 'Relations',
    items: [
      { code: '=', desc: 'Equality' },
      { code: '∈', desc: 'Set Membership (in / e)' },
      { code: '⊆', desc: 'Set Inclusion (subset)' },
      { code: '<', desc: 'Strict Stratum Order' },
    ]
  },
  {
    label: 'Sets & Punctuation',
    items: [
      { code: '{', desc: 'Left Brace (Comprehension / Set)' },
      { code: '|', desc: 'Comprehension Bar ({x | P})' },
      { code: '}', desc: 'Right Brace' },
      { code: '.', desc: 'Quantifier Separator' },
      { code: ',', desc: 'Comma' },
      { code: '(', desc: 'Left Paren' },
      { code: ')', desc: 'Right Paren' },
    ]
  },
  {
    label: 'Variables & Constants',
    items: [
      { code: 'x', desc: 'Variable x' },
      { code: 'y', desc: 'Variable y' },
      { code: 'z', desc: 'Variable z' },
      { code: 'V', desc: 'Universal Set (Closed Constant — Pure NF)' },
      { code: 'N', desc: 'Natural Numbers (stCan Domain under Counting)' },
    ]
  },
  {
    label: 'Quine Flat Pairs',
    items: [
      { code: 'QPair(p, x, y)', desc: 'Quine Type-Level Ordered Pair' },
      { code: 'QProj1(x, p)', desc: 'Quine 1st Projection' },
      { code: 'QProj2(y, p)', desc: 'Quine 2nd Projection' },
      { code: '{x | x = x}', desc: 'Universal Set Comprehension' },
    ]
  }
];

interface SyntaxToolkitProps {
  onInsert: (code: string) => void;
}

export const SyntaxToolkit: React.FC<SyntaxToolkitProps> = ({ onInsert }) => {
  return (
    <div className="syntax-sidebar panel-card">
      <h3>Syntax Toolkit</h3>
      <div style={{ display: 'flex', flexDirection: 'row', flexWrap: 'wrap', gap: '10px', marginTop: '0.5rem' }}>
        {SYNTAX_GROUPS.map((group, gIdx) => (
          <div key={gIdx} className="syntax-group">
            <div style={{ fontSize: '0.75rem', fontWeight: 700, color: 'var(--mono-black, #333)', marginBottom: '0.4rem', textTransform: 'uppercase', letterSpacing: '0.5px' }}>{group.label}</div>
            <div className="syntax-grid">
              {group.items.map((item, idx) => (
                <button
                  key={idx}
                  className="btn btn-outline-secondary btn-sm rounded-0 syntax-btn"
                  style={{ padding: '0.15rem 0.4rem', fontSize: '0.95rem', borderRadius: 0 }}
                  title={item.desc}
                  onClick={() => onInsert(item.code)}
                >
                  <code>{item.code}</code>
                </button>
              ))}
            </div>
          </div>
        ))}
      </div>
    </div>
  );
};
