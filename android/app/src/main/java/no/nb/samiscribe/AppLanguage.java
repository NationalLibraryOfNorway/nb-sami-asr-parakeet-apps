package no.nb.samiscribe;

import android.content.Context;
import android.content.res.Configuration;

import java.util.Locale;

/** Interface only. The recognizer and transcript always use Northern Sámi. */
enum AppLanguage {
    ENGLISH("en", "English"),
    NORTHERN_SAMI("se", "Davvisámegiella"),
    BOKMAL("nb", "Norsk bokmål"),
    NYNORSK("nn", "Norsk nynorsk");

    final Locale locale;
    final String displayName;

    AppLanguage(String tag, String displayName) {
        this.locale = Locale.forLanguageTag(tag);
        this.displayName = displayName;
    }

    static AppLanguage fromTag(String tag) {
        for (AppLanguage language : values()) {
            if (language.locale.getLanguage().equals(tag)) return language;
        }
        return ENGLISH;
    }

    Context localize(Context context) {
        // Use one explicit locale even on phones with multiple preferred languages.
        Configuration config = new Configuration(context.getResources().getConfiguration());
        config.setLocale(locale);
        return context.createConfigurationContext(config);
    }
}
