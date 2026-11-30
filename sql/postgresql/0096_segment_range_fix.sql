-- 资产网段范围数据修复（0096）：0095 的回填 UPDATE 在同一语句内引用
-- start_ip 的新值（SQL SET 右端取旧行值），导致存量行 end_ip 为 NULL；
-- 期间若重扫触发应用层重建，可能产生同 (tenant,asset_type,start_ip) 的
-- 完整重复行。本迁移：1) 先删盲窗期产生的重复行（保留最早的原始行）；
-- 2) 再对剩余 NULL 行重算 end_ip。幂等可重放。

-- 1) 同 start 下存在 end 为 NULL 的原始行时，删除 end 非空的后来重复行。
DELETE FROM public.infra_asset_segment a
 USING public.infra_asset_segment b
 WHERE a.tenant_id = b.tenant_id
   AND a.asset_type = b.asset_type
   AND a.start_ip = b.start_ip
   AND a.start_ip IS NOT NULL
   AND a.end_ip IS NOT NULL
   AND b.end_ip IS NULL
   AND a.id > b.id
   AND a.deleted = 0
   AND b.deleted = 0;

-- 2) 在 start_ip 已回填的基础上重算 end_ip（幂等，仅补 NULL 行）。
UPDATE public.infra_asset_segment
   SET end_ip = start_ip + (CASE
           WHEN position('/' IN cidr) = 0 THEN 0
           ELSE power(2, 32 - split_part(cidr, '/', 2)::bigint)::bigint - 1 END)
 WHERE start_ip IS NOT NULL
   AND end_ip IS NULL
   AND deleted = 0;
