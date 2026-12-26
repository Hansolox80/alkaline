import { describe, expect, it } from 'vitest'
import { brandOf } from './brand'

describe('the card of the PC', () => {
  // The legal name of the maker took the place of the model: "ASUSTeK COMPUTER INC. ROG CRO…".
  it('names the maker of the board as people do', () => {
    const names = ['ASUSTeK COMPUTER INC.', 'Micro-Star International Co., Ltd.', 'Gigabyte Technology Co., Ltd.', 'Dell Inc.', 'SAMSUNG ELECTRONICS CO., LTD.', 'Microsoft Corporation', 'BIOSTAR Group', 'ASRock', 'Alienware', 'LENOVO', 'Framework']
    expect(names.map(brandOf)).toEqual(['ASUS', 'MSI', 'Gigabyte', 'Dell', 'SAMSUNG', 'Microsoft', 'BIOSTAR', 'ASRock', 'Alienware', 'LENOVO', 'Framework'])
    expect(brandOf(null)).toBeNull()
  })
})
