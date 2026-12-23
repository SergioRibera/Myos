-- Weeks start on the day each client chose (or their region's). A summary
-- carries the first day of the client's current week, so the panel labels
-- the adherence weeks and the week's map with the client's own week; every
-- weekly figure in it is a whole week of the client's, whatever day it
-- starts on, so averages over clients stay averages of whole weeks.

ALTER TABLE client_summary ADD COLUMN week_first_day integer
  CHECK (week_first_day IS NULL OR week_first_day BETWEEN 0 AND 73000);

DROP FUNCTION pro_client_summaries(uuid);
CREATE FUNCTION pro_client_summaries(p_client uuid)
  RETURNS TABLE (client_id uuid, last_session_day integer, week_adherence_bp integer,
                 alert_kinds smallint[], alert_values bigint[], updated_at timestamptz,
                 goal smallint, adherence_weeks integer[], map_muscles smallint[],
                 map_levels smallint[], kinds smallint[], alert_details smallint[],
                 alert_since bigint[], week_first_day integer)
  LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog, public AS $$
#variable_conflict use_column
DECLARE
  v_caller uuid := public.consent_caller();
  v_row record;
  v_categories smallint[];
BEGIN
  FOR v_row IN
    SELECT s.* FROM public.client_summary s
    WHERE (p_client IS NULL OR s.client_id = p_client)
      AND EXISTS (SELECT 1 FROM public.consent_grant g
                  WHERE g.client_id = s.client_id AND g.professional_id = v_caller
                    AND public.grant_live(g))
  LOOP
    v_categories := public.professional_categories(v_row.client_id);
    client_id := v_row.client_id;
    updated_at := v_row.updated_at;
    IF 1 = ANY (v_categories) THEN
      last_session_day := v_row.last_session_day;
      week_adherence_bp := v_row.week_adherence_bp;
      goal := v_row.goal;
      adherence_weeks := v_row.adherence_weeks;
      map_muscles := v_row.map_muscles;
      map_levels := v_row.map_levels;
      kinds := v_row.kinds;
      week_first_day := v_row.week_first_day;
    ELSE
      last_session_day := NULL;
      week_adherence_bp := NULL;
      goal := NULL;
      adherence_weeks := '{}';
      map_muscles := '{}';
      map_levels := '{}';
      kinds := '{}';
      week_first_day := NULL;
    END IF;
    SELECT coalesce(array_agg(k ORDER BY n), '{}'), coalesce(array_agg(v ORDER BY n), '{}'),
           coalesce(array_agg(d ORDER BY n), '{}'),
           coalesce(array_agg(public.epoch_ms(t) ORDER BY n), '{}')
    INTO alert_kinds, alert_values, alert_details, alert_since
    FROM unnest(v_row.alert_kinds, v_row.alert_values, v_row.alert_details, v_row.alert_since)
         WITH ORDINALITY AS a (k, v, d, t, n)
    WHERE public.alert_category(k) = ANY (v_categories);
    INSERT INTO public.access_audit (actor_id, client_id, categories, action, rows)
    VALUES (v_caller, v_row.client_id, v_categories, 2, 1);
    RETURN NEXT;
  END LOOP;
END $$;

REVOKE ALL ON FUNCTION pro_client_summaries(uuid) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION pro_client_summaries(uuid) TO myos_runtime;
