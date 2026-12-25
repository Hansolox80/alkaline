import { Card, Page } from '@/components/ui'
import { useI18n } from '@/i18n'
import ComponentsList from '@/modules/components/ComponentsList'

export default function Components() {
  const { t } = useI18n()
  return (
    <Page title={t('nav.settings.components.title')} subtitle={t('comp.subtitle')}>
      <Card>
        <ComponentsList />
      </Card>
    </Page>
  )
}
