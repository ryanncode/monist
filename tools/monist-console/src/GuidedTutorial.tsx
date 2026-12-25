import React, { useState, useEffect } from 'react';

export interface TutorialStep {
  title: string;
  description: React.ReactNode;
  expectedCommand?: RegExp;
  expectedStatsCondition?: (stats: { isStratified?: boolean; mcm?: number } | null) => boolean;
  onSuccessMessage: string;
}

export const TUTORIAL_QUINE_ATOM: TutorialStep[] = [
  {
    title: "1. Universal Set V ∈ V (Closed-Constant Desugaring)",
    description: (
      <>
        <p>In standard ZFC set theory, Foundation forbids self-membership. In pure 1937 Quine NF, <code>V</code> is provably <em>not</em> Strongly Cantorian (Specker&apos;s theorem), yet <code>V ∈ V</code> holds conservatively by eliminating the closed stratified description <code>∀z. z ∈ u ↔ z = z</code> into fresh occurrences <code>V#0 ∈ V#1</code> with every membership edge preserved.</p>
        <p>Evaluate <code>V in V</code> with <strong>Closed Constants (Pure NF)</strong> enabled:</p>
        <pre><code>V in V</code></pre>
      </>
    ),
    expectedCommand: /^V\s+(in|e|∈)\s+V$/,
    expectedStatsCondition: (stats) => stats?.isStratified === true,
    onSuccessMessage: "Stratified via conservative closed-constant desugaring (V#0 → V#1)! Unchecking Closed Constants switches to raw syntactic stratification where V ∈ V collides."
  },
  {
    title: "2. Breaking Stratification (Russell's Paradox)",
    description: (
      <>
        <p>Bound variables inside comprehensions can never split strata — even if named <code>V</code> (<code>{"{V | V ∈ V}"}</code>) or <code>x</code>. Evaluate Russell&apos;s comprehension:</p>
        <pre><code>{"{x | ~(x ∈ x)} ∈ {x | ~(x ∈ x)}"}</code></pre>
      </>
    ),
    expectedCommand: /\{.*\|\s*[~¬]\(.*\s*(∈|in|e)\s*.*\)\}/,
    expectedStatsCondition: (stats) => stats?.isStratified === false && (stats?.mcm ?? 0) < 0,
    onSuccessMessage: "Great job! The engine immediately detected a negative-weight cycle (MCM < 0) and highlighted the contradiction in the live graph."
  },
  {
    title: "3. Wrapping Up",
    description: (
      <>
        <p>You&apos;ve seen how Monist separates conservative Pure NF closed constants (<code>V</code>, <code>Empty</code>), raw syntactic stratification, and opt-in Strongly Cantorian domains (<code>N</code> under the Axiom of Counting)!</p>
      </>
    ),
    onSuccessMessage: ""
  }
];

export const TUTORIAL_ITP_BASICS: TutorialStep[] = [
  {
    title: "1. Getting Help",
    description: (
      <>
        <p>Welcome to the Interactive Theorem Prover! This tutorial walks you through proving a theorem with natural deduction tactics.</p>
        <p>Start by typing <code>help</code> to see all 20 tactics and operators:</p>
        <pre><code>help</code></pre>
      </>
    ),
    expectedCommand: /^help$/,
    onSuccessMessage: "You can see all available tactics and NF syntax. Let's start a proof!"
  },
  {
    title: "2. Starting a Proof",
    description: (
      <>
        <p>To prove a theorem, use <code>theorem &lt;name&gt; &lt;formula&gt;</code> with valid NF atomic formulas (such as <code>x = y</code> or <code>x in A</code>).</p>
        <p>Type:</p>
        <pre><code>theorem id (x = y) -&gt; (x = y)</code></pre>
      </>
    ),
    expectedCommand: /^theorem\s+\w+\s+/,
    onSuccessMessage: "A proof goal has been created. Look at the Active Proof State panel on the right — it displays your active target and live stratification status."
  },
  {
    title: "3. Introducing a Hypothesis",
    description: (
      <>
        <p>To prove an implication, move the antecedent into your context with <code>intro</code>:</p>
        <pre><code>intro h</code></pre>
      </>
    ),
    expectedCommand: /^intro\s+/,
    onSuccessMessage: "Now hypothesis h : x = y is in your context, and the target is x = y."
  },
  {
    title: "4. Closing the Goal & Committing",
    description: (
      <>
        <p>Close the goal with <code>exact h</code>, then register the verified theorem with <code>qed</code>:</p>
        <pre><code>exact h</code></pre>
      </>
    ),
    expectedCommand: /^exact\s+/,
    onSuccessMessage: "Goal closed! Type qed to register the theorem into your session."
  },
  {
    title: "5. What's Next",
    description: (
      <>
        <p>Congratulations! You completed your first interactive proof. Summary:</p>
        <ul>
          <li><code>theorem name formula</code> — start a new proof</li>
          <li><code>intro name</code> — introduce an implication premise or universal variable</li>
          <li><code>exact name</code> — close a goal matching a hypothesis</li>
          <li><code>qed</code> — verify 0 remaining goals and register the theorem</li>
        </ul>
      </>
    ),
    onSuccessMessage: ""
  }
];

interface GuidedTutorialBoxProps {
  lastCommand: string;
  lastStats: { isStratified?: boolean; mcm?: number } | null;
  tutorial: TutorialStep[];
}

export const GuidedTutorialBox: React.FC<GuidedTutorialBoxProps> = ({ lastCommand, lastStats, tutorial }) => {
  const [currentStep, setCurrentStep] = useState(0);
  const [stepCompleted, setStepCompleted] = useState(false);

  useEffect(() => {
    setCurrentStep(0);
    setStepCompleted(false);
  }, [tutorial]);

  useEffect(() => {
    if (stepCompleted || currentStep >= tutorial.length) return;

    const step = tutorial[currentStep];
    let isComplete = false;

    if (!step.expectedCommand && !step.expectedStatsCondition) {
      isComplete = true;
    }

    if (step.expectedCommand && step.expectedStatsCondition) {
      if (step.expectedCommand.test(lastCommand) && step.expectedStatsCondition(lastStats)) {
        isComplete = true;
      }
    } else if (step.expectedCommand && step.expectedCommand.test(lastCommand)) {
      isComplete = true;
    } else if (step.expectedStatsCondition && step.expectedStatsCondition(lastStats)) {
      isComplete = true;
    }

    if (isComplete) {
      setStepCompleted(true);
    }
  }, [lastCommand, lastStats, currentStep, stepCompleted, tutorial]);

  const handleNext = () => {
    setCurrentStep(prev => prev + 1);
    setStepCompleted(false);
  };

  if (currentStep >= tutorial.length) {
    return (
      <div className="active-challenge-box" style={{ marginTop: '20px', border: '1px solid var(--mono-black)', background: 'var(--mono-white)', width: '100%', boxSizing: 'border-box' }}>
        <h4 style={{ color: 'var(--mono-green)' }}>Tutorial Complete!</h4>
        <p>You have finished this interactive guided tutorial. Choose another from the dashboard below.</p>
        <button className="btn-primary rounded-0" onClick={() => { setCurrentStep(0); setStepCompleted(false); }} style={{ width: 'fit-content', padding: '0.5rem 1rem' }}>Restart Tutorial</button>
      </div>
    );
  }

  const step = tutorial[currentStep];

  return (
    <div className="active-challenge-box" style={{ marginTop: '20px', border: '1px solid var(--mono-black)', background: 'var(--mono-white)', width: '100%', boxSizing: 'border-box' }}>
      <h4>Interactive Tutorial: {step.title}</h4>
      <div style={{ padding: '10px 0' }}>
        {step.description}
      </div>

      {stepCompleted ? (
        <div style={{ marginTop: '15px', padding: '15px', background: 'rgba(46, 125, 50, 0.1)', border: '1px solid var(--mono-green)' }}>
          <strong style={{ color: 'var(--mono-green)' }}>Success!</strong> {step.onSuccessMessage}
          <div style={{ marginTop: '15px' }}>
            <button className="btn-primary rounded-0" onClick={handleNext} style={{ padding: '0.5rem 1.5rem' }}>Next Step →</button>
          </div>
        </div>
      ) : (
        <div style={{ marginTop: '15px', padding: '10px', fontStyle: 'italic', color: '#666', borderLeft: '3px solid var(--mono-black)' }}>
          Awaiting input... Evaluate the required command to continue.
        </div>
      )}
    </div>
  );
};

export const TUTORIAL_ITP_SUBSET_TRANS: TutorialStep[] = [
  {
    title: "1. Transitivity of Subset",
    description: (
      <>
        <p>This theorem exercises nested universal quantifiers, conjunction destructuring, and backward reasoning via <code>apply</code>.</p>
        <p>Type:</p>
        <pre><code>theorem Subset_Trans forall A B C z. (((z e A -&gt; z e B) /\ (z e B -&gt; z e C)) -&gt; (z e A -&gt; z e C))</code></pre>
      </>
    ),
    expectedCommand: /^theorem\s+Subset_Trans/,
    onSuccessMessage: "Great! The theorem is initialized."
  },
  {
    title: "2. Introducing Variables and Premises",
    description: (
      <>
        <p>Use <code>intro</code> to strip universal quantifiers and the implication premise into your context.</p>
        <p>Run <code>intro A</code>, <code>intro B</code>, <code>intro C</code>, <code>intro z</code>, then:</p>
        <pre><code>intro H</code></pre>
      </>
    ),
    expectedCommand: /^intro\s+H$/,
    onSuccessMessage: "Variables and the premise are now in context."
  },
  {
    title: "3. Destructing the Conjunction",
    description: (
      <>
        <p>Split hypothesis <code>H</code> into <code>H1</code> and <code>H2</code>:</p>
        <pre><code>destruct H H1 H2</code></pre>
      </>
    ),
    expectedCommand: /^destruct\s+H\s+H1\s+H2$/,
    onSuccessMessage: "The premise is split into H1 and H2."
  },
  {
    title: "4. Preparing the Final Goal",
    description: (
      <>
        <p>Introduce the hypothesis <code>z e A</code>:</p>
        <pre><code>intro Hz</code></pre>
      </>
    ),
    expectedCommand: /^intro\s+Hz$/,
    onSuccessMessage: "Goal is now z ∈ C."
  },
  {
    title: "5. Backward Reasoning",
    description: (
      <>
        <p>Apply <code>H2</code> to reduce the goal to <code>z ∈ B</code>:</p>
        <pre><code>apply H2</code></pre>
      </>
    ),
    expectedCommand: /^apply\s+H2$/,
    onSuccessMessage: "Goal is now z ∈ B."
  },
  {
    title: "6. Closing the Proof",
    description: (
      <>
        <p>Run <code>apply H1</code>, then close with <code>exact Hz</code> (and commit with <code>qed</code>):</p>
        <pre><code>exact Hz</code></pre>
      </>
    ),
    expectedCommand: /^exact\s+Hz$/,
    onSuccessMessage: "Proof complete! Type qed to register Subset_Trans."
  }
];

export const TUTORIAL_ITP_DISTRIBUTIVITY: TutorialStep[] = [
  {
    title: "1. Distributivity of Intersection Over Union",
    description: (
      <>
        <p>This benchmark exercises branching proofs over disjunctions.</p>
        <p>Type:</p>
        <pre><code>theorem Distributivity_LR forall x A B C. ((x e A /\ (x e B \/ x e C)) -&gt; ((x e A /\ x e B) \/ (x e A /\ x e C)))</code></pre>
      </>
    ),
    expectedCommand: /^theorem\s+Distributivity_LR/,
    onSuccessMessage: "Theorem created."
  },
  {
    title: "2. Destructing Nested Hypotheses",
    description: (
      <>
        <p>Run <code>intro x</code>, <code>intro A</code>, <code>intro B</code>, <code>intro C</code>, <code>intro H</code>, then destruct <code>H</code>:</p>
        <pre><code>destruct H HA HBC</code></pre>
      </>
    ),
    expectedCommand: /^destruct\s+H\s+HA\s+HBC$/,
    onSuccessMessage: "You now have HA and the disjunction HBC in context."
  },
  {
    title: "3. Branching the Proof State",
    description: (
      <>
        <p>Destructing disjunction <code>HBC</code> splits the proof state into two subgoals:</p>
        <pre><code>destruct HBC HB HC</code></pre>
      </>
    ),
    expectedCommand: /^destruct\s+HBC\s+HB\s+HC$/,
    onSuccessMessage: "The proof state has branched into two goals!"
  },
  {
    title: "4. Solving the Left Branch",
    description: (
      <>
        <p>Run <code>left</code>, then <code>split</code>, then <code>exact HA</code> and <code>exact HB</code>:</p>
        <pre><code>exact HB</code></pre>
      </>
    ),
    expectedCommand: /^exact\s+HB$/,
    onSuccessMessage: "First branch closed."
  },
  {
    title: "5. Solving the Right Branch",
    description: (
      <>
        <p>Now run <code>right</code>, <code>split</code>, <code>exact HA</code>, and <code>exact HC</code> (then <code>qed</code>):</p>
        <pre><code>exact HC</code></pre>
      </>
    ),
    expectedCommand: /^exact\s+HC$/,
    onSuccessMessage: "Proof complete! Type qed to register Distributivity_LR."
  }
];

export const TUTORIAL_ITP_STRATEGIC_CUT: TutorialStep[] = [
  {
    title: "1. The Strategic Cut",
    description: (
      <>
        <p>The topologically-gated <code>cut</code> tactic checks stratification before introducing a lemma named <code>Cut</code> (rejecting unstratified formulas like <code>x in x</code> with an Extensionality Collision).</p>
        <p>Type:</p>
        <pre><code>theorem Union_Addition forall x A B. (x e A -&gt; (x e A \/ x e B))</code></pre>
      </>
    ),
    expectedCommand: /^theorem\s+Union_Addition/,
    onSuccessMessage: "Theorem created."
  },
  {
    title: "2. Injecting a Verified Cut Formula",
    description: (
      <>
        <p>Run <code>intro x</code>, <code>intro A</code>, <code>intro B</code>, <code>intro H</code>, then inject the cut formula:</p>
        <pre><code>cut (x e A \/ x e B)</code></pre>
      </>
    ),
    expectedCommand: /^cut\s+/,
    onSuccessMessage: "Cut certified! Goal 1 now has hypothesis Cut : (x ∈ A ∨ x ∈ B), and Goal 2 asks you to prove the cut formula."
  },
  {
    title: "3. Using the Cut Hypothesis",
    description: (
      <>
        <p>Close Goal 1 directly with hypothesis <code>Cut</code>:</p>
        <pre><code>exact Cut</code></pre>
      </>
    ),
    expectedCommand: /^exact\s+Cut$/,
    onSuccessMessage: "Goal 1 closed! Now prove the cut subgoal."
  },
  {
    title: "4. Proving the Cut Subgoal",
    description: (
      <>
        <p>Select the left disjunct with <code>left</code>, then close with <code>exact H</code> (and commit with <code>qed</code>):</p>
        <pre><code>exact H</code></pre>
      </>
    ),
    expectedCommand: /^exact\s+H$/,
    onSuccessMessage: "Proof complete! Type qed to register Union_Addition."
  }
];
