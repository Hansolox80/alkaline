import { loadLang } from '@/i18n'

// English is the reference language, so the tests read its texts unless they load another one.
await loadLang('en')
