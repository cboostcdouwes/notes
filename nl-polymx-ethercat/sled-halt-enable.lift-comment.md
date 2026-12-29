Correction to my comment above about the light lift (ECOMODUL): a fault reset often did **not** bring it back after a safety stop. The reset was sent for only 10 ms, which is too short for the drive. That is fixed separately in #NEW_PR.

The lift does not have the bug from #114. I have now also tested opening the safety circuit while the lift brakes for a stop: its drive goes to Fault, and the lift stays still after the safety reset.
