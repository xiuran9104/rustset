-- 资产网段数值化范围（0095）：支持单 IP / CIDR / 范围（a-b，含末段简写）/
-- 逗号换行批量等多种文本表达式，统一解析为数值起止存储与匹配。
-- 1) start_ip/end_ip：IPv4 数值起止（bigint）；
-- 2) 存量行按 cidr 纯算术回填（split_part，避免 inet 类型，四库可移植）；
-- 3) 唯一约束改为 (tenant_id, asset_type, start_ip, end_ip)（范围去重）。

ALTER TABLE public.infra_asset_segment
    ADD COLUMN IF NOT EXISTS start_ip bigint,
    ADD COLUMN IF NOT EXISTS end_ip bigint;

UPDATE public.infra_asset_segment
   SET start_ip = (split_part(split_part(cidr, '/', 1), '.', 1)::bigint * 16777216
                 + split_part(split_part(cidr, '/', 1), '.', 2)::bigint * 65536
                 + split_part(split_part(cidr, '/', 1), '.', 3)::bigint * 256
                 + split_part(split_part(cidr, '/', 1), '.', 4)::bigint),
       end_ip = start_ip + (CASE
           WHEN position('/' IN cidr) = 0 THEN 0
           ELSE power(2, 32 - split_part(cidr, '/', 2)::bigint)::bigint - 1 END)
 WHERE start_ip IS NULL
   AND deleted = 0;

DROP INDEX IF EXISTS uk_infra_asset_segment;

CREATE UNIQUE INDEX IF NOT EXISTS uk_infra_asset_segment
    ON public.infra_asset_segment(tenant_id, asset_type, start_ip, end_ip)
    WHERE deleted = 0;
