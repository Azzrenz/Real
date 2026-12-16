// English for the skills market (P3). Keys are the exact Chinese source text.

export const enSkills: Record<string, string> = {
  技能: 'Skills',
  已装技能: 'Installed',
  '还没有技能。用 /技能名 调用，或从下面市场装一个。':
    'No skills yet. Call one with /name, or install from the market below.',
  '停用（不注入、不进索引，文件不动）': 'Disable (no injection, no index entry, files untouched)',
  启用: 'Enable',
  切换失败: 'Could not toggle that skill',
  技能市场: 'Market',
  索引已连: 'index connected',
  '索引里没有可装的技能。': 'Nothing installable in this index.',
  已装: 'Installed',
  '索引文件放在：': 'Index file goes here:',
  '装上就能用 /名字 调它': 'Call one with /name once installed',
  '索引项没有下载地址': 'This index entry has no download URL',
  '查看权限并安装': 'Review permissions and install',
  安装: 'Install',
  '安装中…': 'Installing…',
  '已安装「{name}」': 'Installed "{name}"',
  安装失败: 'Install failed',
  '安装「{name}」': 'Install "{name}"',
  '这个技能会得到：': 'This skill will be granted:',
  '技能正文会被注入提示词。写文件与执行命令的权限，等于把这两件事交给它写的流程。':
    'A skill body is injected into the prompt. Write and run permissions hand those two things to whatever procedure it describes.',
  取消: 'Cancel',
  确认安装: 'Install',

  // ── 用户自己加技能（冷启动不依赖索引）──
  '＋ 新建技能': 'New skill',
  '导入 .md / .zip': 'Import .md / .zip',
  '读取中…': 'Reading…',
  '写一条，或把别人给的技能文件丢进来': 'Write one, or drop in a skill file someone gave you',
  '还没有技能。点上面「新建技能」写一条，或导入一个 .md / .zip 文件。':
    'No skills yet. Use "New skill" above, or import a .md / .zip file.',
  '这台电脑还没接技能索引。不影响使用：上面就能新建或导入技能。':
    'No market index is connected on this machine. That is fine — create or import a skill above.',
  '以后想接索引，把 market.json 放在：': 'To connect an index later, put market.json here:',
  '已装好「{name}」，聊天里输入 /{name} 调用': 'Installed "{name}". Type /{name} in the chat to use it',
  '已导入「{name}」，聊天里输入 /{name} 调用': 'Imported "{name}". Type /{name} in the chat to use it',
  '这个技能文件是空的': 'That skill file is empty',
  '只支持 .md 技能文件或 .zip 技能包': 'Only .md skill files and .zip skill packages are supported',
  导入失败: 'Import failed',
  '来自本地文件：{file}': 'From local file: {file}',

  // ── 房间与名册的界面动作 ──
  '把 {name} 请出这间房': 'Remove {name} from this room',
  '移除失败': 'Could not remove that member',
  '再点一次确认删除': 'Click again to confirm deletion',
  '归档': 'Archived',
};
