-- 0027: 任务中插话（文字 + 截图/附件）
--
-- 根因：/api/sessions/{id}/interject 只收 text，前端遇到「运行中 + 有附件」只能把整条消息
-- 攒在本地排队，等本轮结束/用户点停止才真正发出 —— 表现为「插了图必须停下任务才插进去」。
--
-- 修复：插话行加 attachments 列（JSON：{meta, blocks, ctx}，与普通发送同一套附件处理产物）。
-- 轮边界注入时把 blocks 带进模型输入、ctx 拼进插话文本，meta 随事件下发供气泡回显图片。
ALTER TABLE interjections ADD COLUMN attachments TEXT;
