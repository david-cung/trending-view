-- Country filter combined with the default subscriber sort is served by one
-- index walk (no temporary sort). The prefix still serves plain country
-- lookups, so the single-column index is replaced.
DROP INDEX idx_channels_country;
CREATE INDEX idx_channels_country_subs
    ON channels (declared_country, COALESCE(subscriber_count, -1), id);
