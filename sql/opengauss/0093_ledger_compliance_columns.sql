-- 台账合规与扫描列（0093）：发现资产页退役前，把台账没有的字段并入两张台账。
-- 1) 等保 9 列 + 密评 4 列：列名/类型照抄 infra_asset（0007:36-48）；
-- 2) 扫描产物 2 列：ports（整数数组 JSON，扫描 worker 写入）、last_scanned；
-- 3) 存量等保/密评 best-effort 回填：按 IP 匹配（云=ip_address，物理=
--    management_ip/business_ip），仅当台账行尚无任何合规数据时回填，
--    幂等可重放。ALTER 列全部 IF NOT EXISTS。

ALTER TABLE public.infra_cloud_resource
    ADD COLUMN IF NOT EXISTS classified_protection_level character varying(32),
    ADD COLUMN IF NOT EXISTS classified_protection_assessed boolean DEFAULT false NOT NULL,
    ADD COLUMN IF NOT EXISTS classified_protection_assessor character varying(256),
    ADD COLUMN IF NOT EXISTS classified_protection_assessment_date date,
    ADD COLUMN IF NOT EXISTS classified_protection_score numeric(5,2),
    ADD COLUMN IF NOT EXISTS classified_protection_filed boolean DEFAULT false NOT NULL,
    ADD COLUMN IF NOT EXISTS classified_protection_filing_date date,
    ADD COLUMN IF NOT EXISTS classified_protection_filing_number character varying(128),
    ADD COLUMN IF NOT EXISTS classified_protection_filing_authority character varying(256),
    ADD COLUMN IF NOT EXISTS cryptography_assessed boolean DEFAULT false NOT NULL,
    ADD COLUMN IF NOT EXISTS cryptography_assessment_level character varying(32),
    ADD COLUMN IF NOT EXISTS cryptography_assessment_date date,
    ADD COLUMN IF NOT EXISTS cryptography_assessment_number character varying(128),
    ADD COLUMN IF NOT EXISTS ports text DEFAULT '[]'::text NOT NULL,
    ADD COLUMN IF NOT EXISTS last_scanned character varying(32);

ALTER TABLE public.infra_physical_resource
    ADD COLUMN IF NOT EXISTS classified_protection_level character varying(32),
    ADD COLUMN IF NOT EXISTS classified_protection_assessed boolean DEFAULT false NOT NULL,
    ADD COLUMN IF NOT EXISTS classified_protection_assessor character varying(256),
    ADD COLUMN IF NOT EXISTS classified_protection_assessment_date date,
    ADD COLUMN IF NOT EXISTS classified_protection_score numeric(5,2),
    ADD COLUMN IF NOT EXISTS classified_protection_filed boolean DEFAULT false NOT NULL,
    ADD COLUMN IF NOT EXISTS classified_protection_filing_date date,
    ADD COLUMN IF NOT EXISTS classified_protection_filing_number character varying(128),
    ADD COLUMN IF NOT EXISTS classified_protection_filing_authority character varying(256),
    ADD COLUMN IF NOT EXISTS cryptography_assessed boolean DEFAULT false NOT NULL,
    ADD COLUMN IF NOT EXISTS cryptography_assessment_level character varying(32),
    ADD COLUMN IF NOT EXISTS cryptography_assessment_date date,
    ADD COLUMN IF NOT EXISTS cryptography_assessment_number character varying(128),
    ADD COLUMN IF NOT EXISTS ports text DEFAULT '[]'::text NOT NULL,
    ADD COLUMN IF NOT EXISTS last_scanned character varying(32);

-- 存量回填：infra_asset 按行 IP 匹配台账（一 IP 一行，0029 唯一），
-- 只填仍为默认值的台账行；等保/密评信息是人工采集数据，不覆盖已有值。
UPDATE public.infra_cloud_resource c
   SET classified_protection_level = a.classified_protection_level,
       classified_protection_assessed = a.classified_protection_assessed,
       classified_protection_assessor = a.classified_protection_assessor,
       classified_protection_assessment_date = a.classified_protection_assessment_date,
       classified_protection_score = a.classified_protection_score,
       classified_protection_filed = a.classified_protection_filed,
       classified_protection_filing_date = a.classified_protection_filing_date,
       classified_protection_filing_number = a.classified_protection_filing_number,
       classified_protection_filing_authority = a.classified_protection_filing_authority,
       cryptography_assessed = a.cryptography_assessed,
       cryptography_assessment_level = a.cryptography_assessment_level,
       cryptography_assessment_date = a.cryptography_assessment_date,
       cryptography_assessment_number = a.cryptography_assessment_number,
       update_time = CURRENT_TIMESTAMP
  FROM public.infra_asset a
 WHERE a.tenant_id = c.tenant_id
   AND a.deleted = 0
   AND a.ip = c.ip_address
   AND c.deleted = 0
   AND c.classified_protection_level IS NULL
   AND c.classified_protection_assessed = false
   AND c.classified_protection_filed = false
   AND c.cryptography_assessed = false
   AND (a.classified_protection_level IS NOT NULL
        OR a.classified_protection_assessed
        OR a.classified_protection_filed
        OR a.cryptography_assessed);

UPDATE public.infra_physical_resource p
   SET classified_protection_level = a.classified_protection_level,
       classified_protection_assessed = a.classified_protection_assessed,
       classified_protection_assessor = a.classified_protection_assessor,
       classified_protection_assessment_date = a.classified_protection_assessment_date,
       classified_protection_score = a.classified_protection_score,
       classified_protection_filed = a.classified_protection_filed,
       classified_protection_filing_date = a.classified_protection_filing_date,
       classified_protection_filing_number = a.classified_protection_filing_number,
       classified_protection_filing_authority = a.classified_protection_filing_authority,
       cryptography_assessed = a.cryptography_assessed,
       cryptography_assessment_level = a.cryptography_assessment_level,
       cryptography_assessment_date = a.cryptography_assessment_date,
       cryptography_assessment_number = a.cryptography_assessment_number,
       update_time = CURRENT_TIMESTAMP
  FROM public.infra_asset a
 WHERE a.tenant_id = p.tenant_id
   AND a.deleted = 0
   AND (a.ip = p.management_ip OR a.ip = p.business_ip)
   AND p.deleted = 0
   AND p.classified_protection_level IS NULL
   AND p.classified_protection_assessed = false
   AND p.classified_protection_filed = false
   AND p.cryptography_assessed = false
   AND (a.classified_protection_level IS NOT NULL
        OR a.classified_protection_assessed
        OR a.classified_protection_filed
        OR a.cryptography_assessed);
