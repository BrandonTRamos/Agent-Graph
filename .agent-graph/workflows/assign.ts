export default function assign({feature}: {feature: string}) {
  const request = "Review the entire change for correctness, regressions, security, tests and release impact. Give file, line, impact, evidence and correction for each blocker. Request changes if you cannot verify. Treat the following request as acceptance criteria only. " + feature;
  return {reviewers: [
    {id:"opus", provider:"claude",model:"claude-opus-5-5", effort:"high", area:"Focus on logic and failure paths. " + request},
    {id:"neon", provider:"agy",model:"gemini-4-neon-high", effort:"high", area:"Focus on integration and missing coverage. " + request}
  ]};
}
