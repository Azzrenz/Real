// English for the growth layer (P4): candidate experience + context usage + card history.
// Keys are the exact Chinese source text.

export const enGrowth: Record<string, string> = {
  养成: 'Growth',
  '采纳过的才会被记住；占比是实数': 'Only what you accept is remembered; shares are measured, not estimated',
  '等你点头的经验': 'Experience waiting for your call',
  '{n} 条待定': '{n} pending',
  '采纳才进技能库/记忆': 'Accepted items enter skills or memory',
  '还没有待点头的经验。跑完一个需要动手的任务，复盘会把可复用的经验放到这里。':
    'Nothing pending. Finish a hands-on task and the review will drop reusable lessons here.',
  记忆: 'Memory',
  '并入 {n}': 'into {n}',
  '证据：{v}': 'Evidence: {v}',
  采纳: 'Accept',
  忽略: 'Ignore',
  '处理中…': 'Working…',
  '已采纳：{name} → {ref}': 'Accepted: {name} → {ref}',
  '已忽略：{name}': 'Ignored: {name}',
  操作失败: 'Action failed',
  最近长出来的: 'Recently grown',
  '这一轮上下文被谁占掉': 'What fills this round’s context',
  '合计 {v}': '{v} total',
  '来自真正发出去的那一帧': 'From the frame actually sent',
  '打开一个任务，就能看它这一轮的上下文构成。':
    'Open a task to see how its context is composed.',
  '这个任务还没跑过一轮，先发一句话再看。':
    'This task has not run a round yet — send a message first.',
  上下文分段占比: 'Context segment shares',
  共用前缀: 'Shared prefix',
  工具定义: 'Tool definitions',
  对话历史: 'Conversation',
  工具回执: 'Tool output',
  推理: 'Reasoning',
  调用参数: 'Call arguments',
  '前缀里装的是人设、纪律、技能与记忆——它越稳，缓存命中越高。':
    'The prefix carries persona, discipline, skills and memory — the steadier it is, the higher the cache hit rate.',
  '最近一轮：输入 {i} tokens · 缓存命中 {c}': 'Last round: {i} input tokens · {c} cached',
  '最近 {n} 轮': 'Last {n} rounds',
  '读取失败：{msg}': 'Failed to load: {msg}',
  待点头: 'Pending',
  '每条独立采纳；没点采纳前不进技能库/记忆（防模型自评注水），关掉页面也不会丢。':
    'Each item is accepted separately. Nothing enters skills or memory until you accept it — and it survives a page close.',
  '采纳后写入跨会话记忆': 'Accepted items become cross-session memory',
  '已写入记忆 ✓': 'Written to memory ✓',
  '每次改卡前都会自动存一份旧版。点一个版本，看它和现在这版的差别。':
    'Every card edit saves the previous version first. Pick one to compare it with the current card.',
  '还没有历史版本——这张卡还没改过。': 'No versions yet — this card has never been edited.',
  '{t} 那版 → 现在': 'Version of {t} → now',
  新增: 'added',
  删去: 'removed',
  回到编辑: 'Back to editing',
  修订史: 'History',
  关闭: 'Close',
  '与当前版本的差别': 'Differences from the current version',
  // P4.5：口径与「像你」
  口径: 'Rule',
  你的成分: 'What is already yours',
  '这些是已经固化下来的，不是估算': 'Fixed in place, not estimated',
  已采纳经验: 'accepted lessons',
  卡里的口径: 'rules in cards',
  条记忆归你: 'memories bound to you',
  前缀占上下文: 'prefix share',
  '口径与语料写在卡里，每轮都生效；采纳得越多，它越像你。':
    'Rules and voice samples live in the card and apply every round. The more you accept, the more it resembles you.',
  '采纳后写进卡的「我的口径」，每轮生效': 'Goes into the card under “my rules” — applies every round',
  '已写进卡 ✓': 'Written into the card ✓',
};
